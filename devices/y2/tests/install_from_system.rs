// SPDX-License-Identifier: AGPL-3.0-only

//! The start-up script that installs the Sonora Pocket a system came with
//! (`scripts/S05sonora-install`), run as it is but for its paths, which lead
//! into a folder that stands in for the player.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

const SCRIPT: &str = include_str!("../scripts/S05sonora-install");
const NEW: &str = "0.10.0";
const RUNTIME: &str = "py3.13.18-3";

struct Player(PathBuf);

impl Player {
    /// A player whose system came with version `NEW`, with nothing of
    /// Sonora Pocket's in its data yet.
    fn new(name: &str) -> Player {
        let folder = std::env::temp_dir().join(format!("sonora-carried-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        for sub in ["system", "data", "splash"] {
            fs::create_dir_all(folder.join(sub)).unwrap();
        }
        let player = Player(folder);
        symlink(player.root().join("current/sonora-pocket"), player.0.join("reborn")).unwrap();
        fs::write(player.0.join("df"), "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/x 819200 1 400000 1% /data\n").unwrap();
        let made = player.0.join("made");
        version(&made.join("app"), NEW, RUNTIME);
        program(&made.join("runtime/python/bin/python3"));
        for name in ["app", "runtime"] {
            sh(&format!("cd {} && tar -C {name} -cf - . | gzip > ../system/{name}.tar.gz", made.display()));
        }
        fs::remove_dir_all(made).unwrap();
        sh(&format!("cd {}/system && sha256sum app.tar.gz runtime.tar.gz > SHA256SUMS && echo 70000 110000 > SIZES", player.0.display()));
        player.system("VERSION", NEW);
        player.system("RUNTIME", RUNTIME);
        player
    }

    fn root(&self) -> PathBuf {
        self.0.join("data/apps/sonora")
    }

    fn system(&self, name: &str, text: &str) {
        fs::write(self.0.join("system").join(name), format!("{text}\n")).unwrap();
    }

    /// Give it a version, and the runtime that goes with it.
    fn has(&self, version_: &str, runtime: &str) {
        let root = self.root();
        version(&root.join("versions").join(version_), version_, runtime);
        program(&root.join("runtimes").join(runtime).join("python/bin/python3"));
        fs::create_dir_all(root.join("state")).unwrap();
    }

    fn points(&self, name: &str, version: &str) {
        symlink(format!("versions/{version}"), self.root().join(name)).unwrap();
    }

    fn pointed(&self, name: &str) -> Option<String> {
        fs::read_link(self.root().join(name)).ok()?.to_str().map(str::to_owned)
    }

    fn folders(&self, name: &str) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(self.root().join(name)).map(|d| d.flatten().map(|e| e.file_name().into_string().unwrap()).collect()).unwrap_or_default();
        found.sort();
        found
    }

    fn shown(&self, name: &str) -> String {
        fs::read_to_string(self.0.join("splash").join(name)).unwrap_or_default().trim().to_owned()
    }

    /// Start it. What the script had to say comes back.
    fn start(&self) -> String {
        let here = self.0.display();
        let script = SCRIPT
            .replace("df -Pk /data", &format!("cat {here}/df"))
            .replace("/usr/share/sonora-pocket", &format!("{here}/system"))
            .replace("/data/apps/sonora", &format!("{here}/data/apps/sonora"))
            .replace("/run/reborn-splash", &format!("{here}/splash"))
            .replace("/usr/bin/reborn", &format!("{here}/reborn"))
            .replace("/dev/kmsg", &format!("{here}/said"))
            .replace("sync", ":");
        fs::write(self.0.join("script"), script).unwrap();
        let done = Command::new("sh").arg(self.0.join("script")).arg("start").output().unwrap();
        assert!(done.status.success());
        assert_eq!(String::from_utf8_lossy(&done.stderr), "", "nothing goes wrong on the way");
        fs::read_to_string(self.0.join("said")).unwrap_or_default()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sh(command: &str) {
    assert!(Command::new("sh").arg("-c").arg(command).status().unwrap().success(), "{command}");
}

fn program(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "#!/bin/sh\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn version(folder: &Path, version: &str, runtime: &str) {
    program(&folder.join("sonora-pocket"));
    fs::create_dir_all(folder.join("app/backend")).unwrap();
    fs::write(folder.join("VERSION"), format!("{version}\n")).unwrap();
    fs::write(folder.join("RUNTIME"), format!("{runtime}\n")).unwrap();
}

#[test]
fn an_older_version_makes_way() {
    let player = Player::new("older");
    // 0.9.0 is older than 0.10.0, though its letters come after.
    player.has("0.8.0", "py3.13.18-1");
    player.has("0.9.0", RUNTIME);
    player.points("current", "0.9.0");
    player.points("previous", "0.8.0");
    let root = player.root();
    fs::write(root.join("state/settings.json"), "{}").unwrap();
    fs::write(root.join("state/usage.json"), r#"{"share":false}"#).unwrap();
    fs::write(root.join("state/starting"), "0.9.0 2").unwrap();
    // Left from an install that was cut short.
    fs::create_dir_all(root.join("versions/0.10.0.new/half")).unwrap();

    assert_eq!(player.start(), "Sonora Pocket: installed version 0.10.0 over 0.9.0\n");
    assert_eq!(player.pointed("current").as_deref(), Some("versions/0.10.0"));
    assert_eq!(player.pointed("previous").as_deref(), Some("versions/0.9.0"));
    assert_eq!(player.folders("versions"), ["0.10.0", "0.9.0"]);
    assert_eq!(player.folders("runtimes"), [RUNTIME], "one that no version needs goes");
    assert!(root.join("current/sonora-pocket").exists() && root.join("current/app/backend").is_dir());
    assert!(root.join("state/settings.json").exists(), "the settings stay");
    assert_eq!(fs::read_to_string(root.join("state/usage.json")).unwrap(), r#"{"share":false}"#, "nobody is asked again whether to share statistics");
    assert!(!root.join("state/starting").exists());
    assert_eq!((player.shown("version"), player.shown("phase")), (NEW.into(), "sonora_install_100".into()));

    // The next start has nothing to do.
    fs::remove_file(player.0.join("said")).unwrap();
    fs::remove_file(player.0.join("splash/phase")).unwrap();
    assert_eq!((player.start(), player.shown("phase")), (String::new(), String::new()));
}

#[test]
fn a_runtime_it_lacks_comes_along() {
    let player = Player::new("runtime");
    player.has("0.0.2", "py3.13.18-2");
    player.points("current", "0.0.2");
    player.start();
    assert_eq!(player.pointed("current").as_deref(), Some("versions/0.10.0"));
    assert_eq!(player.folders("runtimes"), ["py3.13.18-2", RUNTIME], "the version to go back to keeps its own");
}

#[test]
fn a_player_with_none_gets_it() {
    let player = Player::new("none");
    assert_eq!(player.start(), "Sonora Pocket: installed version 0.10.0\n");
    assert_eq!((player.pointed("current").as_deref(), player.pointed("previous")), (Some("versions/0.10.0"), None));
    assert_eq!(player.folders("runtimes"), [RUNTIME]);
    assert_eq!(fs::metadata(player.root()).unwrap().permissions().mode() & 0o777, 0o700);

    // One whose program is gone has none either.
    let player = Player::new("broken");
    player.has("0.11.0", RUNTIME);
    player.points("current", "0.11.0");
    fs::remove_file(player.root().join("current/sonora-pocket")).unwrap();
    player.start();
    assert_eq!((player.pointed("current").as_deref(), player.pointed("previous")), (Some("versions/0.10.0"), None));
}

#[test]
fn what_is_as_new_or_newer_stays() {
    for have in ["0.10.0", "0.10.0+20261227182301", "0.10.1", "0.11.0", "1.0.0"] {
        let player = Player::new(&format!("newer-{have}"));
        player.has(have, RUNTIME);
        player.points("current", have);
        assert_eq!(player.start(), "", "{have}");
        assert_eq!(player.pointed("current"), Some(format!("versions/{have}")));
        assert_eq!((player.folders("versions").len(), player.shown("phase")), (1, String::new()));
    }
}

#[test]
fn one_that_did_not_run_here_is_not_tried_again() {
    let player = Player::new("refused");
    player.has("0.9.0", RUNTIME);
    player.points("current", "0.9.0");
    fs::write(player.root().join("state/refused"), NEW).unwrap();
    assert_eq!(player.start(), "");
    assert_eq!(player.pointed("current").as_deref(), Some("versions/0.9.0"));
}

#[test]
fn a_player_with_another_app_in_front_is_left_alone() {
    let player = Player::new("reborn");
    fs::remove_file(player.0.join("reborn")).unwrap();
    program(&player.0.join("reborn"));
    assert_eq!(player.start(), "");
    assert!(!player.root().exists());
}

#[test]
fn what_cannot_be_installed_leaves_the_old_version() {
    let damaged = |player: &Player| fs::write(player.0.join("system/app.tar.gz"), "not what it was").unwrap();
    let full = |player: &Player| fs::write(player.0.join("df"), "Filesystem\n/dev/x 819200 1 90000 1% /data\n").unwrap();
    for (name, spoil) in [("damaged", &damaged as &dyn Fn(&Player)), ("full", &full)] {
        let player = Player::new(name);
        player.has("0.9.0", RUNTIME);
        player.points("current", "0.9.0");
        spoil(&player);
        let said = player.start();
        assert!(said.ends_with("Sonora Pocket: version 0.10.0 was not installed\n"), "{name}: {said}");
        assert_eq!(player.pointed("current").as_deref(), Some("versions/0.9.0"));
        assert_eq!((player.folders("versions"), player.shown("version")), (vec!["0.9.0".to_owned()], "0.9.0".into()));
        assert_eq!(player.pointed("previous"), None);
    }
}

#[test]
fn the_version_to_go_back_to_makes_room() {
    let player = Player::new("room");
    player.has("0.8.0", RUNTIME);
    player.has("0.9.0", RUNTIME);
    player.points("current", "0.9.0");
    player.points("previous", "0.8.0");
    fs::write(player.0.join("df"), "Filesystem\n/dev/x 819200 1 90000 1% /data\n").unwrap();
    player.start();
    // It still doesn't fit here, but the version that runs was never touched.
    assert_eq!(player.folders("versions"), ["0.9.0"]);
    assert_eq!((player.pointed("current").as_deref(), player.pointed("previous")), (Some("versions/0.9.0"), None));
}

#[test]
fn the_start_screen_knows_its_steps() {
    let known = include_str!("../splash/src/main.rs");
    for step in ["sonora_install\"", "sonora_install_10\"", "sonora_install_90\"", "sonora_install_100\""] {
        assert!(known.contains(&format!("(\"{step}")), "{step}");
    }
}
