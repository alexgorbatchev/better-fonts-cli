package app

import (
	"bytes"
	"errors"
	"net"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/alexgorbatchev/better-fonts/internal/asar"
	"github.com/alexgorbatchev/better-fonts/internal/config"
	"github.com/alexgorbatchev/better-fonts/internal/driver/native"
	"github.com/alexgorbatchev/better-fonts/internal/sysutil"
)

type mockRunner struct {
	commands [][]string
	failNext bool
}

func (m *mockRunner) Run(name string, args ...string) error {
	m.commands = append(m.commands, append([]string{name}, args...))
	if m.failNext {
		return errors.New("mock runner error")
	}
	return nil
}

func (m *mockRunner) Output(name string, args ...string) ([]byte, error) {
	m.commands = append(m.commands, append([]string{name}, args...))
	if m.failNext {
		return nil, errors.New("mock runner error")
	}
	if name == "plutil" {
		return []byte("SampleApp\n"), nil
	}
	return []byte("mock output"), nil
}

func createFakeAppBundle(t *testing.T, baseDir, appName, asarName, preloadRelPath string, preloadContent []byte) string {
	t.Helper()
	appPath := filepath.Join(baseDir, appName+".app")
	resDir := filepath.Join(appPath, "Contents", "Resources")
	if err := os.MkdirAll(resDir, 0o755); err != nil {
		t.Fatalf("create fake app res dir: %v", err)
	}

	// Add fake electron framework binary so DisableFuses succeeds
	fwDir := filepath.Join(appPath, "Contents", "Frameworks", "Electron Framework.framework")
	_ = os.MkdirAll(fwDir, 0o755)
	var fwBin bytes.Buffer
	fwBin.WriteString(sysutil.FuseSentinel)
	fwBin.WriteByte(1)
	fwBin.WriteByte(8)
	fwBin.Write([]byte{'0', '1', '0', '0', '1', '1', '0', '1'})
	_ = os.WriteFile(filepath.Join(fwDir, "Electron Framework"), fwBin.Bytes(), 0o755)

	files := map[string][]byte{
		preloadRelPath: preloadContent,
		"index.js":     []byte("console.log('app index');"),
	}
	arch, err := asar.CreateArchive(files)
	if err != nil {
		t.Fatalf("create archive: %v", err)
	}

	asarFullPath := filepath.Join(resDir, asarName)
	if err := arch.Save(asarFullPath); err != nil {
		t.Fatalf("save fake asar: %v", err)
	}

	return appPath
}

func TestBuiltinsRegistry(t *testing.T) {
	builtins := GetBuiltinApps()
	if len(builtins) < 6 {
		t.Fatalf("expected at least 6 builtin apps, got %d", len(builtins))
	}

	ids := make(map[string]bool)
	for _, a := range builtins {
		ids[a.ID] = true

		// Test ResolveAsarPath if present
		if a.ResolveAsarPath != nil {
			path, err := a.ResolveAsarPath(a.AppPath)
			if err != nil || path == "" {
				t.Errorf("ResolveAsarPath failed for %s: %v, path=%q", a.ID, err, path)
			}
		}
	}

	for _, expectedID := range []string{"paseo", "signal", "slack", "rekordbox", "engine-dj", "telegram", "chatgpt", "amp", "orca", "claude"} {
		if !ids[expectedID] {
			t.Errorf("missing expected builtin app %q", expectedID)
		}
	}

	// Test resolveRekordboxPath
	rPath := resolveRekordboxPath()
	if rPath == "" {
		t.Fatalf("resolveRekordboxPath returned empty string")
	}
}

func TestNativeHookBuiltins(t *testing.T) {
	for _, tc := range []struct {
		id     string
		name   string
		bundle string
	}{
		{id: "amp", name: "Amp", bundle: "Amp.app"},
	} {
		t.Run(tc.id, func(t *testing.T) {
			for _, a := range GetBuiltinApps() {
				if a.ID != tc.id {
					continue
				}
				if a.Driver != DriverNativeHook {
					t.Fatalf("expected %s driver %s, got %s", tc.id, DriverNativeHook, a.Driver)
				}
				if a.ProcessName != tc.name || a.Name != tc.name {
					t.Fatalf("unexpected %s identity: name=%q process=%q", tc.id, a.Name, a.ProcessName)
				}
				if filepath.Base(a.AppPath) != tc.bundle {
					t.Fatalf("expected %s path to end in %s, got %s", tc.id, tc.bundle, a.AppPath)
				}
				if !a.NeedsCodesign {
					t.Fatalf("expected %s to require codesigning", tc.id)
				}
				return
			}
			t.Fatalf("%s builtin not found in GetBuiltinApps()", tc.id)
		})
	}
}

func TestResolveApplicationsPath(t *testing.T) {
	home := t.TempDir()
	t.Setenv("HOME", home)
	bundleName := "BetterFontsResolverFixture.app"

	if got, want := resolveApplicationsPath(bundleName), filepath.Join("/Applications", bundleName); got != want {
		t.Fatalf("expected fallback to %s when no bundle exists, got %s", want, got)
	}

	userBundle := filepath.Join(home, "Applications", bundleName)
	if err := os.MkdirAll(userBundle, 0o755); err != nil {
		t.Fatalf("creating user bundle fixture: %v", err)
	}
	if got := resolveApplicationsPath(bundleName); got != userBundle {
		t.Fatalf("expected user Applications bundle %s, got %s", userBundle, got)
	}
}

func TestClaudeAppSupport(t *testing.T) {
	tempDir := t.TempDir()
	originalPreload := []byte("console.log('claude preload');\n")
	appPath := createFakeAppBundle(t, tempDir, "Claude", "app.asar", ".vite/build/mainView.js", originalPreload)

	var claudeBuiltin *App
	for _, a := range GetBuiltinApps() {
		if a.ID == "claude" {
			appCopy := a
			claudeBuiltin = &appCopy
			break
		}
	}
	if claudeBuiltin == nil {
		t.Fatalf("claude builtin not found in GetBuiltinApps()")
	}

	if claudeBuiltin.Driver != DriverElectron {
		t.Fatalf("expected claude driver to be %s, got %s", DriverElectron, claudeBuiltin.Driver)
	}
	if claudeBuiltin.PreloadRelPath != ".vite/build/mainView.js" {
		t.Fatalf("expected PreloadRelPath to be .vite/build/mainView.js, got %s", claudeBuiltin.PreloadRelPath)
	}

	// Test ResolveAsarPath
	resolvedAsar, err := claudeBuiltin.ResolveAsarPath(appPath)
	if err != nil {
		t.Fatalf("ResolveAsarPath failed: %v", err)
	}
	expectedAsar := filepath.Join(appPath, "Contents", "Resources", "app.asar")
	if resolvedAsar != expectedAsar {
		t.Fatalf("expected asar path %s, got %s", expectedAsar, resolvedAsar)
	}

	// Test Patch and Unpatch using Claude's configuration
	claudeApp := *claudeBuiltin
	claudeApp.AppPath = appPath

	opts := PatchOptions{
		Font:        "Maple Mono Normal NF",
		Restart:     false,
		DryRun:      false,
		Runner:      &mockRunner{},
		TempBaseDir: filepath.Join(tempDir, "work"),
	}

	// Initial status
	st := claudeApp.Status()
	if !st.Installed {
		t.Fatalf("expected Claude fake app to be installed")
	}
	if st.Patched {
		t.Fatalf("expected Claude fake app to not be patched initially")
	}

	// Patch
	if err := claudeApp.Patch(opts); err != nil {
		t.Fatalf("Patch Claude app failed: %v", err)
	}

	st = claudeApp.Status()
	if !st.Patched {
		t.Fatalf("expected Claude fake app to be patched after Patch()")
	}
	if st.CurrentFont != "Maple Mono Normal NF" {
		t.Fatalf("expected font to be %q, got %q", "Maple Mono Normal NF", st.CurrentFont)
	}

	// Unpatch
	if err := claudeApp.Unpatch(opts); err != nil {
		t.Fatalf("Unpatch Claude app failed: %v", err)
	}

	st = claudeApp.Status()
	if st.Patched {
		t.Fatalf("expected Claude fake app to not be patched after Unpatch()")
	}
}

func TestOrcaAppSupport(t *testing.T) {
	tempDir := t.TempDir()
	originalPreload := []byte("console.log('orca preload');\n")
	appPath := createFakeAppBundle(t, tempDir, "Orca", "app.asar", "out/preload/index.js", originalPreload)

	var orcaBuiltin *App
	for _, a := range GetBuiltinApps() {
		if a.ID == "orca" {
			appCopy := a
			orcaBuiltin = &appCopy
			break
		}
	}
	if orcaBuiltin == nil {
		t.Fatalf("orca builtin not found in GetBuiltinApps()")
	}
	if orcaBuiltin.Driver != DriverElectron {
		t.Fatalf("expected orca driver %s, got %s", DriverElectron, orcaBuiltin.Driver)
	}
	if orcaBuiltin.ProcessName != "Orca" || filepath.Base(orcaBuiltin.AppPath) != "Orca.app" {
		t.Fatalf("unexpected orca identity: process=%q path=%s", orcaBuiltin.ProcessName, orcaBuiltin.AppPath)
	}
	if !orcaBuiltin.DisableFuses || !orcaBuiltin.NeedsCodesign {
		t.Fatalf("expected orca to disable fuses and codesign, got fuses=%v codesign=%v", orcaBuiltin.DisableFuses, orcaBuiltin.NeedsCodesign)
	}

	resolvedAsar, err := orcaBuiltin.ResolveAsarPath(appPath)
	if err != nil {
		t.Fatalf("ResolveAsarPath failed: %v", err)
	}
	if expected := filepath.Join(appPath, "Contents", "Resources", "app.asar"); resolvedAsar != expected {
		t.Fatalf("expected asar path %s, got %s", expected, resolvedAsar)
	}

	orcaApp := *orcaBuiltin
	orcaApp.AppPath = appPath
	opts := PatchOptions{
		Font:        "Maple Mono Normal NF",
		Runner:      &mockRunner{},
		TempBaseDir: filepath.Join(tempDir, "work"),
	}

	if st := orcaApp.Status(); !st.Installed || st.Patched {
		t.Fatalf("expected unpatched installed Orca fixture, got installed=%v patched=%v", st.Installed, st.Patched)
	}
	if err := orcaApp.Patch(opts); err != nil {
		t.Fatalf("Patch Orca app failed: %v", err)
	}
	st := orcaApp.Status()
	if !st.Patched || st.CurrentFont != "Maple Mono Normal NF" {
		t.Fatalf("expected Orca patched with Maple Mono Normal NF, got patched=%v font=%q", st.Patched, st.CurrentFont)
	}
	if err := orcaApp.Unpatch(opts); err != nil {
		t.Fatalf("Unpatch Orca app failed: %v", err)
	}
	if st := orcaApp.Status(); st.Patched {
		t.Fatalf("expected Orca fixture to be unpatched after Unpatch()")
	}
}

func TestChatGPTAppSupport(t *testing.T) {
	tempDir := t.TempDir()
	originalPreload := []byte("console.log('chatgpt preload');\n")
	appPath := createFakeAppBundle(t, tempDir, "ChatGPT", "app.asar", ".vite/build/preload.js", originalPreload)
	asarPath := filepath.Join(appPath, "Contents", "Resources", "app.asar")
	originalAsar, err := os.ReadFile(asarPath)
	if err != nil {
		t.Fatal(err)
	}
	modulesDir := filepath.Join(appPath, "Contents", "Resources", "cua_node", "lib", "node_modules")
	binDir := filepath.Join(modulesDir, ".bin")
	const linkTarget = "../@oai/cua-repl/bin/cua-repl.mjs"
	targetPath := filepath.Join(binDir, linkTarget)
	for _, dir := range []string{binDir, filepath.Dir(targetPath)} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	const replContent = "console.log('cua-repl');"
	if err := os.WriteFile(targetPath, []byte(replContent), 0o755); err != nil {
		t.Fatal(err)
	}
	linkPath := filepath.Join(binDir, "cua-repl")
	if err := os.Symlink(linkTarget, linkPath); err != nil {
		t.Fatal(err)
	}

	var chatgptBuiltin *App
	for _, a := range GetBuiltinApps() {
		if a.ID == "chatgpt" {
			appCopy := a
			chatgptBuiltin = &appCopy
			break
		}
	}
	if chatgptBuiltin == nil {
		t.Fatalf("chatgpt builtin not found in GetBuiltinApps()")
	}

	// Test Patch and Unpatch using ChatGPT's configuration
	chatgptApp := *chatgptBuiltin
	chatgptApp.AppPath = appPath

	opts := PatchOptions{
		Font:        "Maple Mono Normal NF",
		Restart:     false,
		DryRun:      false,
		Runner:      &mockRunner{},
		TempBaseDir: filepath.Join(tempDir, "work"),
	}

	macosDir := filepath.Join(appPath, "Contents", "MacOS")
	if err := os.MkdirAll(macosDir, 0o755); err != nil {
		t.Fatal(err)
	}
	binaryPath := filepath.Join(macosDir, "ChatGPT")
	originalBinary := []byte("original executable")
	if err := os.WriteFile(binaryPath, originalBinary, 0o755); err != nil {
		t.Fatal(err)
	}
	chatgptApp.BinaryName = "ChatGPT"
	if _, _, err := native.BuildArtifacts(opts.Font, opts.TempBaseDir, sysutil.DefaultRunner); err != nil {
		t.Fatal(err)
	}

	// Initial status
	st := chatgptApp.Status()
	if !st.Installed {
		t.Fatalf("expected ChatGPT fake app to be installed")
	}
	if st.Patched {
		t.Fatalf("expected ChatGPT fake app to not be patched initially")
	}

	// Patch
	if err := chatgptApp.Patch(opts); err != nil {
		t.Fatalf("Patch ChatGPT app failed: %v", err)
	}

	st = chatgptApp.Status()
	if !st.Patched {
		t.Fatalf("expected ChatGPT fake app to be patched after Patch()")
	}
	if st.CurrentFont != "Maple Mono Normal NF" {
		t.Fatalf("expected font to be %q, got %q", "Maple Mono Normal NF", st.CurrentFont)
	}

	if got, err := os.ReadFile(binaryPath + ".orig"); err != nil || !bytes.Equal(got, originalBinary) {
		t.Fatalf("original executable backup = %q, %v", got, err)
	}
	if got, err := os.ReadFile(asarPath); err != nil || !bytes.Equal(got, originalAsar) {
		t.Fatalf("native patch changed the ASAR archive: %v", err)
	}

	// Unpatch
	if err := chatgptApp.Unpatch(opts); err != nil {
		t.Fatalf("Unpatch ChatGPT app failed: %v", err)
	}

	st = chatgptApp.Status()
	if st.Patched {
		t.Fatalf("expected ChatGPT fake app to not be patched after Unpatch()")
	}
	if got, err := os.ReadFile(binaryPath); err != nil || !bytes.Equal(got, originalBinary) {
		t.Fatalf("restored executable = %q, %v", got, err)
	}
	if got, err := os.Readlink(linkPath); err != nil || got != linkTarget {
		t.Fatalf("cua-repl symlink after patch/unpatch = %q, %v; want %q", got, err, linkTarget)
	}
	if got, err := os.ReadFile(linkPath); err != nil || string(got) != replContent {
		t.Fatalf("cua-repl content after patch/unpatch = %q, %v", got, err)
	}
}

func TestSlackAsarResolution(t *testing.T) {
	tempDir := t.TempDir()
	slackApp := filepath.Join(tempDir, "Slack.app")
	resDir := filepath.Join(slackApp, "Contents", "Resources")
	_ = os.MkdirAll(resDir, 0o755)

	var slackBuiltin *App
	for _, a := range GetBuiltinApps() {
		if a.ID == "slack" {
			appCopy := a
			slackBuiltin = &appCopy
			break
		}
	}
	if slackBuiltin == nil {
		t.Fatalf("slack builtin not found")
	}

	// 1. With standard app.asar
	_ = os.WriteFile(filepath.Join(resDir, "app.asar"), []byte("standard"), 0o644)
	res, err := slackBuiltin.ResolveAsarPath(slackApp)
	if err != nil || !strings.HasSuffix(res, "app.asar") {
		t.Fatalf("expected app.asar, got %s, err %v", res, err)
	}

	// 2. With arch-specific app-arm64.asar or app-x64.asar
	_ = os.WriteFile(filepath.Join(resDir, "app-arm64.asar"), []byte("arm64"), 0o644)
	_ = os.WriteFile(filepath.Join(resDir, "app-x64.asar"), []byte("x64"), 0o644)
	res, err = slackBuiltin.ResolveAsarPath(slackApp)
	if err != nil || (!strings.HasSuffix(res, "app-arm64.asar") && !strings.HasSuffix(res, "app-x64.asar")) {
		t.Fatalf("expected arch asar, got %s, err %v", res, err)
	}

	// 3. When neither exists (fallback)
	_ = os.Remove(filepath.Join(resDir, "app.asar"))
	_ = os.Remove(filepath.Join(resDir, "app-arm64.asar"))
	_ = os.Remove(filepath.Join(resDir, "app-x64.asar"))
	res, err = slackBuiltin.ResolveAsarPath(slackApp)
	if err != nil || (!strings.HasSuffix(res, "app-arm64.asar") && !strings.HasSuffix(res, "app-x64.asar")) {
		t.Fatalf("expected arch fallback, got %s, err %v", res, err)
	}
}

func TestAppPatchAndUnpatchElectron(t *testing.T) {
	t.Setenv("XDG_CACHE_HOME", t.TempDir())
	tempDir := t.TempDir()
	originalPreload := []byte("console.log('original preload');\n")
	appPath := createFakeAppBundle(t, tempDir, "TestApp", "app.asar", "preload.bundle.js", originalPreload)

	testApp := App{
		ID:             "testapp",
		Name:           "TestApp",
		AppPath:        appPath,
		ProcessName:    "TestApp",
		Driver:         DriverElectron,
		PatchMarker:    "fonted-test-patch",
		PreloadRelPath: "preload.bundle.js",
		ResolveAsarPath: func(p string) (string, error) {
			return filepath.Join(p, "Contents", "Resources", "app.asar"), nil
		},
		DisableFuses:  true,
		NeedsCodesign: true,
	}

	opts := PatchOptions{
		Font:        "Maple Mono Normal NF",
		Restart:     true,
		DryRun:      false,
		Runner:      &mockRunner{},
		TempBaseDir: filepath.Join(tempDir, "work"),
	}

	// 1. Initial status -> unpatched
	st := testApp.Status()
	if !st.Installed {
		t.Fatalf("expected app to be installed")
	}
	if st.Patched {
		t.Fatalf("expected app to NOT be patched initially")
	}

	// 2. Dry run
	opts.DryRun = true
	if err := testApp.Patch(opts); err != nil {
		t.Fatalf("Patch dry-run failed: %v", err)
	}
	if testApp.Status().Patched {
		t.Fatalf("expected app not to be patched after dry run")
	}
	opts.DryRun = false

	// 3. Real Patch app
	if err := testApp.Patch(opts); err != nil {
		t.Fatalf("Patch failed: %v", err)
	}

	// Verify status after patch
	st = testApp.Status()
	if !st.Patched {
		t.Fatalf("expected app to be patched after Patch()")
	}
	if st.CurrentFont != "Maple Mono Normal NF" {
		t.Fatalf("expected font to be %q, got %q", "Maple Mono Normal NF", st.CurrentFont)
	}

	// 4. Re-patch with different font
	opts.Font = "JetBrains Mono"
	opts.NoBackup = true
	if err := testApp.Patch(opts); err != nil {
		t.Fatalf("Re-patch failed: %v", err)
	}
	st = testApp.Status()
	if st.CurrentFont != "JetBrains Mono" {
		t.Fatalf("expected font to be %q, got %q", "JetBrains Mono", st.CurrentFont)
	}
	for _, pattern := range []string{appPath + ".backup-*", filepath.Join(tempDir, ".better-fonts-*")} {
		if backups, err := filepath.Glob(pattern); err != nil || len(backups) != 0 {
			t.Fatalf("no-backup patch left backups: %v, err = %v", backups, err)
		}
	}
	opts.NoBackup = false

	// 5. Unpatch dry run
	opts.DryRun = true
	if err := testApp.Unpatch(opts); err != nil {
		t.Fatalf("Unpatch dry-run failed: %v", err)
	}
	opts.DryRun = false

	// 6. Real Unpatch app
	opts.Restart = true
	if err := testApp.Unpatch(opts); err != nil {
		t.Fatalf("Unpatch failed: %v", err)
	}

	st = testApp.Status()
	if st.Patched {
		t.Fatalf("expected app to NOT be patched after Unpatch()")
	}

	// Verify content inside asar is back to original
	asarFile, _ := testApp.ResolveAsarPath(appPath)
	arch, err := asar.OpenArchive(asarFile)
	if err != nil {
		t.Fatalf("open asar after unpatch: %v", err)
	}
	defer arch.Close()

	content, err := arch.ExtractFile("preload.bundle.js")
	if err != nil {
		t.Fatalf("extract preload: %v", err)
	}
	if strings.Contains(string(content), testApp.PatchMarker) {
		t.Fatalf("preload still contains patch marker after unpatch")
	}

	// 7. Test Patch with default TempBaseDir = ""
	opts.TempBaseDir = ""
	if err := testApp.Patch(opts); err != nil {
		t.Fatalf("Patch with empty TempBaseDir failed: %v", err)
	}
}

func TestPatchNativeWithoutBackup(t *testing.T) {
	tempDir := t.TempDir()
	appPath := filepath.Join(tempDir, "Test.app")
	macosDir := filepath.Join(appPath, "Contents", "MacOS")
	if err := os.MkdirAll(macosDir, 0o755); err != nil {
		t.Fatal(err)
	}
	binary := filepath.Join(macosDir, "Test")
	const original = "original executable"
	if err := os.WriteFile(binary, []byte(original), 0o755); err != nil {
		t.Fatal(err)
	}
	mock := &mockRunner{}
	opts := PatchOptions{Font: "Test Font", Runner: mock, TempBaseDir: filepath.Join(tempDir, "cache")}
	dylib, launcher, err := native.BuildArtifacts(opts.Font, opts.TempBaseDir, mock)
	if err != nil {
		t.Fatal(err)
	}
	for _, path := range []string{dylib, launcher} {
		if err := os.WriteFile(path, []byte("test artifact"), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	a := App{AppPath: appPath, Driver: DriverNativeHook, BinaryName: "Test"}
	if err := a.Patch(opts); err != nil {
		t.Fatal(err)
	}
	backup := binary + ".bak"

	opts.NoBackup = true
	opts.DryRun = true
	if err := a.Patch(opts); err != nil {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(backup); err != nil || string(data) != original {
		t.Fatalf("dry run modified the backup: %q, %v", data, err)
	}

	opts.DryRun = false
	mock.failNext = true
	if err := a.Patch(opts); err == nil || !strings.Contains(err.Error(), "codesigning") {
		t.Fatalf("expected signing failure, got %v", err)
	}
	if data, err := os.ReadFile(backup); err != nil || string(data) != original {
		t.Fatalf("failed patch modified the live backup: %q, %v", data, err)
	}

	mock.failNext = false
	for range 2 {
		if err := a.Patch(opts); err != nil {
			t.Fatal(err)
		}
		if _, err := os.Lstat(backup); !os.IsNotExist(err) {
			t.Fatalf("no-backup patch left the redundant executable: %v", err)
		}
		if data, err := os.ReadFile(binary + ".orig"); err != nil || string(data) != original {
			t.Fatalf("launcher lost the original executable: %q, %v", data, err)
		}
	}
	if err := a.Unpatch(opts); err != nil {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(binary); err != nil || string(data) != original {
		t.Fatalf("unpatch did not restore the original executable: %q, %v", data, err)
	}
	if stage, err := filepath.Glob(filepath.Join(tempDir, ".better-fonts-*")); err != nil || len(stage) != 0 {
		t.Fatalf("patch left staging directories: %v, %v", stage, err)
	}
}

func TestNativeSigningFailureLeavesLiveBundleUntouched(t *testing.T) {
	tempDir := t.TempDir()
	appPath := filepath.Join(tempDir, "Test.app")
	macosDir := filepath.Join(appPath, "Contents", "MacOS")
	if err := os.MkdirAll(macosDir, 0o755); err != nil {
		t.Fatal(err)
	}
	binary := filepath.Join(macosDir, "Test")
	const original = "original executable"
	if err := os.WriteFile(binary, []byte(original), 0o755); err != nil {
		t.Fatal(err)
	}
	mock := &mockRunner{}
	opts := PatchOptions{Font: "Test Font", Runner: mock, TempBaseDir: filepath.Join(tempDir, "cache")}
	dylib, launcher, err := native.BuildArtifacts(opts.Font, opts.TempBaseDir, mock)
	if err != nil {
		t.Fatal(err)
	}
	for _, path := range []string{dylib, launcher} {
		if err := os.WriteFile(path, []byte("test artifact"), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	a := App{AppPath: appPath, Driver: DriverNativeHook, BinaryName: "Test"}
	assertPristine := func(step string) {
		t.Helper()
		entries, err := os.ReadDir(macosDir)
		if err != nil || len(entries) != 1 || entries[0].Name() != "Test" {
			t.Fatalf("%s: live MacOS directory changed: %v, %v", step, entries, err)
		}
		if data, err := os.ReadFile(binary); err != nil || string(data) != original {
			t.Fatalf("%s: live executable changed: %q, %v", step, data, err)
		}
		if stage, err := filepath.Glob(filepath.Join(tempDir, ".better-fonts-*")); err != nil || len(stage) != 0 {
			t.Fatalf("%s: left staging directories: %v, %v", step, stage, err)
		}
	}

	mock.failNext = true
	if err := a.Patch(opts); err == nil || !strings.Contains(err.Error(), "codesigning") {
		t.Fatalf("expected signing failure, got %v", err)
	}
	assertPristine("failed patch")

	mock.failNext = false
	if err := a.Patch(opts); err != nil {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(binary + ".bak"); err != nil || string(data) != original {
		t.Fatalf("default patch did not keep the executable backup: %q, %v", data, err)
	}
	patched, err := os.ReadFile(binary)
	if err != nil || string(patched) != "test artifact" {
		t.Fatalf("patch did not install the launcher: %q, %v", patched, err)
	}

	mock.failNext = true
	if err := a.Unpatch(opts); err == nil || !strings.Contains(err.Error(), "codesigning") {
		t.Fatalf("expected signing failure, got %v", err)
	}
	if data, err := os.ReadFile(binary); err != nil || !bytes.Equal(data, patched) {
		t.Fatalf("failed unpatch changed the live launcher: %q, %v", data, err)
	}

	mock.failNext = false
	if err := a.Unpatch(opts); err != nil {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(binary); err != nil || string(data) != original {
		t.Fatalf("unpatch did not restore the original executable: %q, %v", data, err)
	}
	if stage, err := filepath.Glob(filepath.Join(tempDir, ".better-fonts-*")); err != nil || len(stage) != 0 {
		t.Fatalf("unpatch left staging directories: %v, %v", stage, err)
	}
}

func TestReplaceStagedRestoresOriginalOnInstallFailure(t *testing.T) {
	tempDir := t.TempDir()
	appPath := filepath.Join(tempDir, "Test.app")
	if err := os.Mkdir(appPath, 0o755); err != nil {
		t.Fatal(err)
	}
	original := filepath.Join(appPath, "original")
	if err := os.WriteFile(original, []byte("original bundle"), 0o644); err != nil {
		t.Fatal(err)
	}

	err := replaceStaged(appPath, "", false, &mockRunner{}, os.RemoveAll)
	if err == nil || !strings.Contains(err.Error(), "installing patched app") {
		t.Fatalf("expected install failure, got %v", err)
	}
	if got, err := os.ReadFile(original); err != nil || string(got) != "original bundle" {
		t.Fatalf("rollback lost the original bundle: %q, %v", got, err)
	}
	if stage, err := filepath.Glob(filepath.Join(tempDir, ".better-fonts-*")); err != nil || len(stage) != 0 {
		t.Fatalf("rollback left staging directories: %v, %v", stage, err)
	}
}

func TestReplaceStagedFailures(t *testing.T) {
	tempDir := t.TempDir()
	noop := func(string) error { return nil }

	missing := filepath.Join(tempDir, "Missing.app")
	if err := replaceStaged(missing, "", false, &mockRunner{}, noop); err == nil || !strings.Contains(err.Error(), "resolving app bundle") {
		t.Fatalf("expected missing bundle error, got %v", err)
	}
	a := App{AppPath: missing, Driver: DriverNativeHook}
	if err := a.Unpatch(PatchOptions{Runner: &mockRunner{}}); err == nil {
		t.Fatalf("expected native unpatch of a missing bundle to fail")
	}

	appPath := filepath.Join(tempDir, "Test.app")
	if err := os.Mkdir(appPath, 0o755); err != nil {
		t.Fatal(err)
	}
	patchErr := errors.New("patch failed")
	if err := replaceStaged(appPath, "", false, &mockRunner{}, func(string) error { return patchErr }); !errors.Is(err, patchErr) {
		t.Fatalf("expected patch error, got %v", err)
	}

	// Another installer replacing the live bundle mid-patch must not be overwritten.
	err := replaceStaged(appPath, "", false, &mockRunner{}, func(string) error {
		if err := os.Rename(appPath, appPath+".old"); err != nil {
			return err
		}
		return os.Mkdir(appPath, 0o755)
	})
	if err == nil || !strings.Contains(err.Error(), "was replaced while preparing") {
		t.Fatalf("expected replaced-bundle error, got %v", err)
	}
	if stage, err := filepath.Glob(filepath.Join(tempDir, ".better-fonts-*")); err != nil || len(stage) != 0 {
		t.Fatalf("failures left staging directories: %v, %v", stage, err)
	}

	mock := &mockRunner{}
	if err := replaceStaged(appPath, "Test", true, mock, noop); err != nil {
		t.Fatal(err)
	}
	if len(mock.commands) != 2 || mock.commands[0][0] != "osascript" || mock.commands[1][0] != "open" {
		t.Fatalf("expected quit then relaunch, got %v", mock.commands)
	}

	macosDir := filepath.Join(appPath, "Contents", "MacOS")
	if err := os.MkdirAll(macosDir, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(macosDir, "Test"), []byte("original"), 0o755); err != nil {
		t.Fatal(err)
	}
	dry := App{AppPath: appPath, Driver: DriverNativeHook, BinaryName: "Test"}
	if err := dry.Unpatch(PatchOptions{DryRun: true, Runner: &mockRunner{}}); err != nil {
		t.Fatalf("native dry-run unpatch failed: %v", err)
	}
}

func TestCopyRollback(t *testing.T) {
	tempDir := t.TempDir()
	const preloadPath = "preload.js"
	appPath := createFakeAppBundle(t, tempDir, "Test", "app.asar", preloadPath, []byte("original"))
	const originalFile = "original.txt"
	if err := os.WriteFile(filepath.Join(appPath, originalFile), []byte("original bundle"), 0o644); err != nil {
		t.Fatal(err)
	}
	app := App{
		ID: "rollback", Name: "Test", AppPath: appPath,
		PreloadRelPath: preloadPath,
		ResolveAsarPath: func(p string) (string, error) {
			return filepath.Join(p, "Contents", "Resources", "app.asar"), nil
		},
	}
	opts := PatchOptions{Runner: &mockRunner{}, TempBaseDir: filepath.Join(tempDir, "work")}
	socketDir := t.TempDir()
	t.Chdir(socketDir)
	socketPath := filepath.Join(socketDir, "s")
	// Bind a relative path so deep TMPDIR values fit the Unix socket limit.
	listener, err := net.ListenUnix("unix", &net.UnixAddr{Name: "s", Net: "unix"})
	if err != nil {
		t.Fatal(err)
	}
	listener.SetUnlinkOnClose(false)
	t.Cleanup(func() {
		if err := listener.Close(); err != nil {
			t.Error(err)
		}
	})
	err = app.applyTransformation(opts, func(preload []byte) ([]byte, error) {
		workApp := filepath.Join(opts.TempBaseDir, app.ID+"-work", filepath.Base(appPath))
		// A socket cannot be copied as a regular file; sort it after the bundle contents.
		if err := os.Rename(socketPath, filepath.Join(workApp, "z-socket")); err != nil {
			return nil, err
		}
		if err := os.WriteFile(filepath.Join(workApp, originalFile), []byte("modified bundle"), 0o644); err != nil {
			return nil, err
		}
		return preload, nil
	})
	if err == nil || !strings.Contains(err.Error(), "copying patched app") {
		t.Fatalf("expected installation copy failure, got %v", err)
	}
	got, err := os.ReadFile(filepath.Join(appPath, originalFile))
	if err != nil || string(got) != "original bundle" {
		t.Fatalf("rollback left partial bundle: content = %q, err = %v", got, err)
	}
	backups, err := filepath.Glob(appPath + ".backup-*")
	if err != nil || len(backups) != 0 {
		t.Fatalf("rollback left backups: %v, err = %v", backups, err)
	}
}

func TestAppPatchAndUnpatchNative(t *testing.T) {
	cacheHome := t.TempDir()
	t.Setenv("XDG_CACHE_HOME", cacheHome)
	tempDir := t.TempDir()
	appPath := filepath.Join(tempDir, "SampleNative.app")
	macosDir := filepath.Join(appPath, "Contents", "MacOS")
	if err := os.MkdirAll(macosDir, 0o755); err != nil {
		t.Fatalf("mkdir macosDir: %v", err)
	}

	plistPath := filepath.Join(appPath, "Contents", "Info.plist")
	if err := os.WriteFile(plistPath, []byte("fake plist"), 0o644); err != nil {
		t.Fatalf("write plist: %v", err)
	}

	binPath := filepath.Join(macosDir, "SampleNative")
	originalBinaryContent := []byte("original mach-o fake binary")
	if err := os.WriteFile(binPath, originalBinaryContent, 0o755); err != nil {
		t.Fatalf("write fake binary: %v", err)
	}

	testApp := App{
		ID:          "samplenative",
		Name:        "SampleNative",
		AppPath:     appPath,
		ProcessName: "SampleNative",
		BinaryName:  "SampleNative",
		Driver:      DriverNativeHook,
	}

	cacheDir := filepath.Join(tempDir, "cache")
	opts := PatchOptions{
		Font:        "Maple Mono Normal NF",
		Restart:     false,
		DryRun:      false,
		Runner:      sysutil.DefaultRunner,
		TempBaseDir: cacheDir,
	}

	// 1. Initial status
	st := testApp.Status()
	if !st.Installed || st.Patched {
		t.Fatalf("initial native status unexpected: %+v", st)
	}

	// 2. Patch with empty TempBaseDir
	opts.TempBaseDir = ""
	if err := testApp.Patch(opts); err != nil {
		t.Fatalf("Patch native with empty TempBaseDir failed: %v", err)
	}
	builds, err := os.ReadDir(filepath.Join(cacheHome, "better-fonts", "build"))
	if err != nil || len(builds) == 0 {
		t.Fatalf("native patch did not use the test-owned cache: %v, %v", builds, err)
	}

	st = testApp.Status()
	if !st.Patched {
		t.Fatalf("expected native app to be patched")
	}

	// Status when BinaryName is empty (resolves dynamically)
	testApp.BinaryName = ""
	stDynamic := testApp.Status()
	if !stDynamic.Patched {
		t.Fatalf("expected dynamic binary name status to be patched")
	}

	// 3. Unpatch with nil runner
	opts.Runner = nil
	if err := testApp.Unpatch(opts); err != nil {
		t.Fatalf("Unpatch native failed: %v", err)
	}

	st = testApp.Status()
	if st.Patched {
		t.Fatalf("expected native app to be unpatched")
	}
}

func TestAppStatus_ErrorCases(t *testing.T) {
	t.Setenv("XDG_CACHE_HOME", t.TempDir())
	tempDir := t.TempDir()

	// 1. Missing app path
	missingApp := App{
		ID:      "missing",
		Name:    "Missing",
		AppPath: filepath.Join(tempDir, "NonExistent.app"),
		Driver:  DriverElectron,
	}
	st := missingApp.Status()
	if st.Installed {
		t.Fatalf("expected Installed=false for missing app")
	}

	// 2. Missing asar file in app bundle
	appDir := filepath.Join(tempDir, "NoAsar.app")
	_ = os.MkdirAll(appDir, 0o755)
	noAsarApp := App{
		ID:      "noasar",
		Name:    "NoAsar",
		AppPath: appDir,
		Driver:  DriverElectron,
		ResolveAsarPath: func(p string) (string, error) {
			return filepath.Join(p, "Contents", "Resources", "missing.asar"), nil
		},
	}
	st = noAsarApp.Status()
	if !st.Installed || st.Error == nil {
		t.Fatalf("expected error for missing asar file: %+v", st)
	}

	// Error resolving asar path
	errResolveApp := App{
		ID:      "errresolve",
		Name:    "ErrResolve",
		AppPath: appDir,
		Driver:  DriverElectron,
		ResolveAsarPath: func(p string) (string, error) {
			return "", errors.New("asar resolve error")
		},
	}
	if st := errResolveApp.Status(); st.Error == nil {
		t.Fatalf("expected error when ResolveAsarPath fails in Status")
	}
	if err := errResolveApp.Patch(PatchOptions{Font: "F", Runner: &mockRunner{}}); err == nil {
		t.Fatalf("expected error when ResolveAsarPath fails in Patch")
	}

	// Corrupt asar in Status
	corruptAsarAppDir := filepath.Join(tempDir, "CorruptAsar.app")
	corruptRes := filepath.Join(corruptAsarAppDir, "Contents", "Resources")
	_ = os.MkdirAll(corruptRes, 0o755)
	_ = os.WriteFile(filepath.Join(corruptRes, "app.asar"), []byte("corrupted asar"), 0o644)
	corruptApp := App{
		ID:             "corrupt",
		Name:           "Corrupt",
		AppPath:        corruptAsarAppDir,
		Driver:         DriverElectron,
		PreloadRelPath: "preload.js",
		ResolveAsarPath: func(p string) (string, error) {
			return filepath.Join(p, "Contents", "Resources", "app.asar"), nil
		},
	}
	if stCorrupt := corruptApp.Status(); stCorrupt.Error == nil {
		t.Fatalf("expected error in Status for corrupted asar")
	}

	// 3. Asar missing preload file
	preloadMissingAppPath := createFakeAppBundle(t, tempDir, "MissingPreload", "app.asar", "other.js", []byte("xyz"))
	missingPreloadApp := App{
		ID:             "missingpreload",
		Name:           "MissingPreload",
		AppPath:        preloadMissingAppPath,
		Driver:         DriverElectron,
		PreloadRelPath: "preload.js",
		ResolveAsarPath: func(p string) (string, error) {
			return filepath.Join(p, "Contents", "Resources", "app.asar"), nil
		},
	}
	st = missingPreloadApp.Status()
	if st.Error == nil {
		t.Fatalf("expected error when preload is missing inside asar")
	}

	// Patching bad asar returns error
	if err := missingPreloadApp.Patch(PatchOptions{Font: "F", Runner: &mockRunner{}}); err == nil {
		t.Fatalf("expected error when preload is missing during Patch")
	}

	// 4. Patch error on missing app
	opts := PatchOptions{Font: "Test", Runner: &mockRunner{}}
	if err := missingApp.Patch(opts); err == nil {
		t.Fatalf("expected Patch on missing app to return error")
	}

	// 5. Native app status error when binary cannot be resolved
	nativeEmptyDir := filepath.Join(tempDir, "NativeEmpty.app")
	_ = os.MkdirAll(nativeEmptyDir, 0o755)
	nativeBadApp := App{
		ID:      "nativebad",
		Name:    "NativeBad",
		AppPath: nativeEmptyDir,
		Driver:  DriverNativeHook,
	}
	stNativeBad := nativeBadApp.Status()
	if stNativeBad.Error == nil {
		t.Fatalf("expected error resolving binary for empty native app")
	}

	// 6. Codesign error during applyTransformation
	validAppPath := createFakeAppBundle(t, tempDir, "FailSignApp", "app.asar", "preload.js", []byte("test"))
	failSignApp := App{
		ID:             "failsign",
		Name:           "FailSign",
		AppPath:        validAppPath,
		Driver:         DriverElectron,
		PreloadRelPath: "preload.js",
		ResolveAsarPath: func(p string) (string, error) {
			return filepath.Join(p, "Contents", "Resources", "app.asar"), nil
		},
		NeedsCodesign: true,
	}
	failRunner := &mockRunner{failNext: true}
	if err := failSignApp.Patch(PatchOptions{Font: "F", Runner: failRunner}); err == nil {
		t.Fatalf("expected error when codesign runner fails in applyTransformation")
	}

	// 7. Error resolving asar in workspace during patch
	failWorkspaceResolveApp := App{
		ID:             "failworkspaceresolve",
		Name:           "FailWorkspaceResolve",
		AppPath:        validAppPath,
		Driver:         DriverElectron,
		PreloadRelPath: "preload.js",
		ResolveAsarPath: func(p string) (string, error) {
			if strings.Contains(p, "-work") {
				return "", errors.New("workspace asar error")
			}
			return filepath.Join(p, "Contents", "Resources", "app.asar"), nil
		},
	}
	if err := failWorkspaceResolveApp.Patch(PatchOptions{Font: "F", Runner: &mockRunner{}}); err == nil {
		t.Fatalf("expected error when ResolveAsarPath fails in workspace")
	}

	// 8. Patching bad asar during applyTransformation
	badAsarAppPath := createFakeAppBundle(t, tempDir, "BadAsarApp", "app.asar", "other.js", []byte("xyz"))
	badAsarApp := App{
		ID:             "badasarapp",
		Name:           "BadAsarApp",
		AppPath:        badAsarAppPath,
		Driver:         DriverElectron,
		PreloadRelPath: "missing_preload.js",
		ResolveAsarPath: func(p string) (string, error) {
			return filepath.Join(p, "Contents", "Resources", "app.asar"), nil
		},
	}
	if err := badAsarApp.Patch(PatchOptions{Font: "F", Runner: &mockRunner{}}); err == nil {
		t.Fatalf("expected error during Patch when preload is missing in workspace")
	}
}

func TestGetAllAppsAndFindApp(t *testing.T) {
	// Nil config -> returns builtins
	apps := GetAllApps(nil)
	if len(apps) == 0 {
		t.Fatalf("expected builtins from GetAllApps(nil)")
	}

	// Config with custom apps
	cfg := &config.Config{
		Font: "Default Font",
		Apps: []string{"*"},
		CustomApps: []config.CustomAppDef{
			{
				ID:          "custom-electron",
				Name:        "Custom Electron",
				Path:        "/Applications/CustomElectron.app",
				Driver:      "electron",
				ProcessName: "CustomElectron",
				AsarPath:    "", // default "app.asar"
				PreloadPath: "preload.js",
			},
			{
				ID:          "custom-native",
				Name:        "Custom Native",
				Path:        "/Applications/CustomNative.app",
				Driver:      "native-hook",
				ProcessName: "CustomNative",
			},
		},
	}

	all := GetAllApps(cfg)

	// Test default asar name resolution on custom-electron
	for _, a := range all {
		if a.ID == "custom-electron" {
			res, _ := a.ResolveAsarPath(a.AppPath)
			if !strings.HasSuffix(res, "app.asar") {
				t.Fatalf("expected default app.asar, got %s", res)
			}
		}
	}

	// Test custom app with absolute asar path
	cfgAbs := &config.Config{
		CustomApps: []config.CustomAppDef{
			{
				ID:       "abs-asar",
				Name:     "Abs Asar",
				Path:     "/Applications/Abs.app",
				AsarPath: "/tmp/abs.asar",
			},
		},
	}
	allAbs := GetAllApps(cfgAbs)
	for _, a := range allAbs {
		if a.ID == "abs-asar" {
			res, _ := a.ResolveAsarPath(a.AppPath)
			if res != "/tmp/abs.asar" {
				t.Fatalf("expected /tmp/abs.asar, got %s", res)
			}
		}
	}

	// Test FindApp
	if a, ok := FindApp(all, "custom-electron"); !ok || a.ID != "custom-electron" {
		t.Fatalf("FindApp custom-electron failed: %v", a)
	}
	if a, ok := FindApp(all, "Custom Native"); !ok || a.ID != "custom-native" {
		t.Fatalf("FindApp Custom Native by Name failed: %v", a)
	}
	if a, ok := FindApp(all, "/Applications/CustomNative.app"); !ok || a.ID != "custom-native" {
		t.Fatalf("FindApp Custom Native by Path failed: %v", a)
	}
	if _, ok := FindApp(all, "non-existent-app-xyz"); ok {
		t.Fatalf("expected FindApp to return false for non-existent query")
	}
}
