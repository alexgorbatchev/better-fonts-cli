package app

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"time"

	"github.com/alexgorbatchev/better-fonts/internal/asar"
	"github.com/alexgorbatchev/better-fonts/internal/config"
	"github.com/alexgorbatchev/better-fonts/internal/driver/native"
	"github.com/alexgorbatchev/better-fonts/internal/patcher"
	"github.com/alexgorbatchev/better-fonts/internal/sysutil"
)

// DriverType defines the patching mechanism used for an application.
type DriverType string

const (
	DriverElectron   DriverType = "electron"
	DriverNativeHook DriverType = "native-hook"
)

// App defines a supported macOS application.
type App struct {
	ID              string
	Name            string
	AppPath         string
	ProcessName     string
	Driver          DriverType
	BinaryName      string
	PatchMarker     string
	PreloadRelPath  string
	ResolveAsarPath func(appPath string) (string, error)
	DisableFuses    bool
	NeedsCodesign   bool
}

// PatchOptions configures the patch or unpatch execution.
type PatchOptions struct {
	Font        string
	Restart     bool
	DryRun      bool
	NoBackup    bool
	Runner      sysutil.Runner
	TempBaseDir string
}

// AppStatus captures the current installation and patch state of an app.
type AppStatus struct {
	ID          string
	Name        string
	AppPath     string
	Driver      DriverType
	Installed   bool
	Patched     bool
	CurrentFont string
	AsarPath    string
	Error       error
}

// Status inspects the app bundle and returns its current state.
func (a *App) Status() AppStatus {
	st := AppStatus{
		ID:      a.ID,
		Name:    a.Name,
		AppPath: a.AppPath,
		Driver:  a.Driver,
	}

	if _, err := os.Stat(a.AppPath); os.IsNotExist(err) {
		st.Installed = false
		return st
	}
	st.Installed = true

	if a.Driver == DriverNativeHook {
		binName := a.BinaryName
		if binName == "" {
			var err error
			binName, err = native.GetAppBinaryName(a.AppPath, sysutil.DefaultRunner)
			if err != nil {
				st.Error = fmt.Errorf("resolving binary name: %w", err)
				return st
			}
		}

		st.Patched = native.IsPatched(a.AppPath, binName)
		if st.Patched {
			st.CurrentFont = native.DetectFont(a.AppPath, config.DefaultFont)
		}
		return st
	}

	// Electron status check
	asarPath, err := a.ResolveAsarPath(a.AppPath)
	if err != nil {
		st.Error = fmt.Errorf("resolving asar path: %w", err)
		return st
	}
	st.AsarPath = asarPath

	if _, err := os.Stat(asarPath); os.IsNotExist(err) {
		st.Error = fmt.Errorf("asar file not found at %s", asarPath)
		return st
	}

	arch, err := asar.OpenArchive(asarPath)
	if err != nil {
		st.Error = fmt.Errorf("opening asar archive %s: %w", asarPath, err)
		return st
	}
	defer arch.Close()

	if !arch.HasFile(a.PreloadRelPath) {
		st.Error = fmt.Errorf("preload %s not found inside asar", a.PreloadRelPath)
		return st
	}

	preloadBytes, err := arch.ExtractFile(a.PreloadRelPath)
	if err != nil {
		st.Error = fmt.Errorf("extracting preload %s: %w", a.PreloadRelPath, err)
		return st
	}

	isPatched, fontName := patcher.DetectPatch(preloadBytes, a.PatchMarker)
	st.Patched = isPatched
	st.CurrentFont = fontName

	return st
}

// Patch applies the font patch to the target application.
func (a *App) Patch(opts PatchOptions) error {
	if a.Driver == DriverNativeHook {
		cacheDir := opts.TempBaseDir
		if cacheDir == "" {
			var err error
			cacheDir, err = config.GetCacheDir()
			if err != nil {
				cacheDir = filepath.Join(os.TempDir(), "better-fonts")
			}
		}
		nativeOpts := native.PatchOptions{
			Font: opts.Font, Restart: opts.Restart, DryRun: opts.DryRun,
			CacheDir: cacheDir, Runner: opts.Runner, NoBackup: opts.NoBackup,
		}
		if opts.DryRun {
			return native.PatchNativeApp(a.AppPath, nativeOpts)
		}

		nativeOpts.Restart = false
		return a.replaceNativeStaged(opts, func(stagedApp string) error {
			return native.PatchNativeApp(stagedApp, nativeOpts)
		})
	}

	return a.applyTransformation(opts, func(oldPreload []byte) ([]byte, error) {
		return patcher.InjectPatch(oldPreload, a.PatchMarker, opts.Font), nil
	})
}

// Unpatch removes the font patch from the target application.
func (a *App) Unpatch(opts PatchOptions) error {
	if a.Driver == DriverNativeHook {
		if opts.DryRun {
			return native.UnpatchNativeApp(a.AppPath, false, true, opts.Runner)
		}
		return a.replaceNativeStaged(opts, func(stagedApp string) error {
			return native.UnpatchNativeApp(stagedApp, false, false, opts.Runner)
		})
	}

	return a.applyTransformation(opts, func(oldPreload []byte) ([]byte, error) {
		return patcher.StripPatch(oldPreload, a.PatchMarker), nil
	})
}

// replaceNativeStaged modifies and re-signs a copy of the bundle, then swaps it
// in. Signing the live bundle in place fails for bundles macOS protects (or
// whose helpers are still running) and leaves a half-patched, unlaunchable app.
func (a *App) replaceNativeStaged(opts PatchOptions, modify func(stagedApp string) error) error {
	runner := opts.Runner
	if runner == nil {
		runner = sysutil.DefaultRunner
	}
	binaryName, err := native.GetAppBinaryName(a.AppPath, runner)
	if err != nil {
		return err
	}
	return replaceStaged(a.AppPath, binaryName, opts.Restart, runner, modify)
}

func (a *App) applyTransformation(opts PatchOptions, transform func([]byte) ([]byte, error)) error {
	runner := opts.Runner
	if runner == nil {
		runner = sysutil.DefaultRunner
	}

	if _, err := os.Stat(a.AppPath); os.IsNotExist(err) {
		return fmt.Errorf("%s not found at %s", a.Name, a.AppPath)
	}

	if opts.DryRun {
		return nil
	}

	if opts.NoBackup {
		return replaceStaged(a.AppPath, a.ProcessName, opts.Restart, runner, func(stagedApp string) error {
			return a.transformElectronApp(stagedApp, runner, opts.NoBackup, transform)
		})
	}

	tempBase := opts.TempBaseDir
	if tempBase == "" {
		cacheDir, err := config.GetCacheDir()
		if err != nil {
			tempBase = filepath.Join(os.TempDir(), "better-fonts")
		} else {
			tempBase = filepath.Join(cacheDir, "work")
		}
	}

	workDir := filepath.Join(tempBase, a.ID+"-work")
	_ = os.RemoveAll(workDir)
	if err := os.MkdirAll(workDir, 0o755); err != nil {
		return fmt.Errorf("creating work directory %s: %w", workDir, err)
	}
	defer os.RemoveAll(workDir)

	workAppPath := filepath.Join(workDir, filepath.Base(a.AppPath))

	// Copy app to temporary workspace
	if err := sysutil.CopyDir(a.AppPath, workAppPath); err != nil {
		return fmt.Errorf("copying %s to workspace: %w", a.AppPath, err)
	}

	if err := a.transformElectronApp(workAppPath, runner, opts.NoBackup, transform); err != nil {
		return err
	}

	// Quit app if restart is enabled
	if opts.Restart && a.ProcessName != "" {
		_ = sysutil.QuitApp(a.ProcessName, runner)
	}

	// Replace original app bundle safely
	backupPath := fmt.Sprintf("%s.backup-%d", a.AppPath, time.Now().UnixNano())
	if err := os.Rename(a.AppPath, backupPath); err != nil {
		return fmt.Errorf("backing up %s: %w", a.AppPath, err)
	}

	if err := sysutil.CopyDir(workAppPath, a.AppPath); err != nil {
		copyErr := fmt.Errorf("copying patched app to %s: %w", a.AppPath, err)
		// Rename cannot restore the backup over a partially copied, nonempty bundle.
		if err := os.RemoveAll(a.AppPath); err != nil {
			return errors.Join(copyErr, fmt.Errorf("removing partial app %s (original preserved at %s): %w", a.AppPath, backupPath, err))
		}
		if err := os.Rename(backupPath, a.AppPath); err != nil {
			return errors.Join(copyErr, fmt.Errorf("restoring original app from %s: %w", backupPath, err))
		}
		return copyErr
	}
	cleanupErr := os.RemoveAll(backupPath)

	if opts.Restart && a.ProcessName != "" {
		_ = sysutil.StartApp(a.ProcessName, runner)
	}
	if cleanupErr != nil {
		return fmt.Errorf("installed patched app, but could not remove backup %s: %w", backupPath, cleanupErr)
	}
	return nil
}

func (a *App) transformElectronApp(workAppPath string, runner sysutil.Runner, requireStagedAsar bool, transform func([]byte) ([]byte, error)) error {
	// Resolve asar file inside workspace
	asarPath, err := a.ResolveAsarPath(workAppPath)
	if err != nil {
		return fmt.Errorf("resolving asar in workspace: %w", err)
	}
	if requireStagedAsar {
		resolved, err := filepath.EvalSymlinks(asarPath)
		if err != nil {
			return fmt.Errorf("resolving staged ASAR archive: %w", err)
		}
		rel, err := filepath.Rel(workAppPath, resolved)
		if err != nil || !filepath.IsLocal(rel) {
			return fmt.Errorf("ASAR archive %s is outside the staged app bundle", asarPath)
		}
		asarPath = resolved
	}

	// Disable fuses if requested
	if a.DisableFuses {
		if err := sysutil.DisableIntegrityValidation(workAppPath, runner); err != nil {
			return fmt.Errorf("disabling integrity validation: %w", err)
		}
	}

	// Patch the asar archive
	tmpPatchedAsar := asarPath + ".tmp"
	if err := asar.PatchAsarFile(asarPath, a.PreloadRelPath, tmpPatchedAsar, transform); err != nil {
		return fmt.Errorf("patching asar archive %s: %w", asarPath, err)
	}

	if err := os.Rename(tmpPatchedAsar, asarPath); err != nil {
		return fmt.Errorf("replacing asar with patched version: %w", err)
	}

	// Codesign the bundle
	if a.NeedsCodesign {
		if err := sysutil.Codesign(workAppPath, runner); err != nil {
			return fmt.Errorf("codesigning patched app bundle: %w", err)
		}
	}

	return nil
}

func replaceStaged(appPath, processName string, restart bool, runner sysutil.Runner, patch func(string) error) (err error) {
	appPath, err = filepath.EvalSymlinks(appPath)
	if err != nil {
		return fmt.Errorf("resolving app bundle: %w", err)
	}
	original, err := os.Stat(appPath)
	if err != nil {
		return fmt.Errorf("checking app bundle: %w", err)
	}

	workDir, err := os.MkdirTemp(filepath.Dir(appPath), ".better-fonts-")
	if err != nil {
		return fmt.Errorf("creating staging directory beside %s: %w", appPath, err)
	}
	var preserveOriginal bool
	defer func() {
		if !preserveOriginal {
			if cleanupErr := os.RemoveAll(workDir); cleanupErr != nil {
				err = errors.Join(err, fmt.Errorf("removing staging directory %s: %w", workDir, cleanupErr))
			}
		}
	}()

	stagedApp := filepath.Join(workDir, filepath.Base(appPath))
	if runtime.GOOS == "darwin" {
		err = sysutil.DefaultRunner.Run("/usr/bin/ditto", appPath, stagedApp)
	} else {
		err = sysutil.CopyDir(appPath, stagedApp)
	}
	if err != nil {
		return fmt.Errorf("copying app to staging directory: %w", err)
	}
	if err := patch(stagedApp); err != nil {
		return err
	}

	if restart && processName != "" {
		_ = sysutil.QuitApp(processName, runner)
		defer sysutil.StartApp(processName, runner)
	}

	current, err := os.Stat(appPath)
	if err != nil {
		return fmt.Errorf("checking live app before installation: %w", err)
	}
	if !os.SameFile(original, current) {
		return fmt.Errorf("%s was replaced while preparing the patch", appPath)
	}

	backupPath := filepath.Join(workDir, "original")
	if err := os.Rename(appPath, backupPath); err != nil {
		return fmt.Errorf("moving original app to staging directory: %w", err)
	}
	if err := os.Rename(stagedApp, appPath); err != nil {
		if restoreErr := os.Rename(backupPath, appPath); restoreErr != nil {
			preserveOriginal = true
			return errors.Join(err, fmt.Errorf("restoring app failed, original preserved at %s: %w", backupPath, restoreErr))
		}
		return fmt.Errorf("installing patched app: %w", err)
	}
	return nil
}

// GetAllApps returns builtin apps combined with any custom apps configured in config.toml.
func GetAllApps(cfg *config.Config) []App {
	apps := append([]App{}, GetBuiltinApps()...)
	if cfg == nil {
		return apps
	}

	for _, custom := range cfg.CustomApps {
		customDef := custom
		driver := DriverElectron
		if strings.ToLower(customDef.Driver) == string(DriverNativeHook) {
			driver = DriverNativeHook
		}

		apps = append(apps, App{
			ID:             customDef.ID,
			Name:           customDef.Name,
			AppPath:        customDef.Path,
			ProcessName:    customDef.ProcessName,
			Driver:         driver,
			PatchMarker:    fmt.Sprintf("fonted-%s-patch", customDef.ID),
			PreloadRelPath: customDef.PreloadPath,
			ResolveAsarPath: func(p string) (string, error) {
				asarName := customDef.AsarPath
				if asarName == "" {
					asarName = "app.asar"
				}
				if filepath.IsAbs(asarName) {
					return asarName, nil
				}
				return filepath.Join(p, "Contents", "Resources", asarName), nil
			},
			DisableFuses:  true,
			NeedsCodesign: true,
		})
	}

	return apps
}

// FindApp locates an app by ID, Name, or AppPath (case-insensitive).
func FindApp(apps []App, query string) (*App, bool) {
	norm := strings.ToLower(strings.TrimSpace(query))
	for _, a := range apps {
		if strings.ToLower(a.ID) == norm || strings.ToLower(a.Name) == norm || strings.ToLower(a.AppPath) == norm {
			appCopy := a
			return &appCopy, true
		}
	}
	return nil, false
}
