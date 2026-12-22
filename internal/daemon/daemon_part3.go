package daemon

import (
	"os"
	"os/exec"
	"path/filepath"
)

// UninstallSystemdUserService stops and removes the systemd user service.
func UninstallSystemdUserService() error {
	unitName := systemdUnitName()
	_ = exec.Command("systemctl", "--user", "disable", "--now", unitName).Run()
	home, err := os.UserHomeDir()
	if err != nil {
		return err
	}
	unitPath := filepath.Join(home, ".config", "systemd", "user", unitName)
	_ = os.Remove(unitPath)
	_ = exec.Command("systemctl", "--user", "daemon-reload").Run()
	return nil
}

// StatusSystemdUserService returns the status of the systemd user service.
func StatusSystemdUserService() (string, error) {
	out, err := exec.Command("systemctl", "--user", "status", "--no-pager", systemdUnitName()).CombinedOutput()
	return string(out), err
}
