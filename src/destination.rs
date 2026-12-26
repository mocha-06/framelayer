use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseCancel, NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{NSFileManager, NSString, NSURL, NSUserDefaults};
use std::path::{Path, PathBuf};

pub(crate) const KEY: &str = "FrameLayerRecordingDirectory";

pub fn standard() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Movies")
        .join(crate::APP_NAME)
}

fn read(defaults: &NSUserDefaults) -> PathBuf {
    defaults
        .stringForKey(&NSString::from_str(KEY))
        .map(|s| PathBuf::from(s.to_string()))
        .filter(|path| path.is_absolute())
        .unwrap_or_else(standard)
}

pub fn load() -> PathBuf {
    read(&NSUserDefaults::standardUserDefaults())
}

fn store(defaults: &NSUserDefaults, path: &Path) -> Result<(), String> {
    let key = NSString::from_str(KEY);
    if path == standard() {
        defaults.removeObjectForKey(&key);
    } else {
        let value = NSString::from_str(path.to_str().ok_or("保存先のパスを記憶できません。")?);
        // SAFETY: NSString is a property-list value and both references outlive the call.
        unsafe { defaults.setObject_forKey(Some(&value), &key) };
    }
    Ok(())
}

pub fn validate(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || !path.is_dir()
        || !path.to_str().is_some_and(|s| {
            NSFileManager::defaultManager().isWritableFileAtPath(&NSString::from_str(s))
        })
    {
        return Err(format!(
            "保存先に書き込めません。ドライブを接続するか、保存先を変更してください。 {}",
            path.display()
        ));
    }
    Ok(())
}

fn choose(current: &Path) -> Result<Option<PathBuf>, String> {
    let mtm = MainThreadMarker::new().ok_or("フォルダ選択画面を開けません。")?;
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setCanCreateDirectories(true);
    panel.setPrompt(Some(&NSString::from_str("保存先に設定")));
    if let Some(start) = current.ancestors().find(|p| p.is_dir())
        && let Some(url) = NSURL::from_directory_path(start)
    {
        panel.setDirectoryURL(Some(&url));
    }
    let response = panel.runModal();
    if response == NSModalResponseCancel {
        return Ok(None);
    }
    if response != NSModalResponseOK {
        return Err("フォルダを選択できませんでした。".into());
    }
    let path = panel
        .URL()
        .and_then(|url| url.to_file_path())
        .ok_or("保存先のパスを取得できません。")?;
    validate(&path)?;
    Ok(Some(path))
}

impl crate::Studio {
    pub fn change_directory(&mut self, reset: bool) {
        if !self.can_switch() {
            return;
        }
        let choice = if reset {
            Ok(Some(standard()))
        } else {
            choose(&self.directory)
        };
        match choice {
            Ok(Some(path)) => match store(&NSUserDefaults::standardUserDefaults(), &path) {
                Ok(()) => self.directory = path,
                Err(e) => self.notice = Some(e),
            },
            Ok(None) => {}
            Err(e) => self.notice = Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::AnyThread;

    #[test]
    fn folder_round_trip_and_reset_in_separate_preferences() {
        let suite = NSString::from_str(&format!(
            "FrameLayer.DestinationTest.{}",
            std::process::id()
        ));
        let open =
            || NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&suite)).unwrap();
        let path = std::env::temp_dir().join("配信 アーカイブ");
        assert!(standard().ends_with("Movies/FrameLayer"));
        store(&open(), &path).unwrap();
        assert_eq!(read(&open()), path);
        store(&open(), &standard()).unwrap();
        assert_eq!(read(&open()), standard());
        assert!(open().stringForKey(&NSString::from_str(KEY)).is_none());
    }

    #[test]
    fn unavailable_custom_directory_is_not_created() {
        let missing =
            std::env::temp_dir().join(format!("framelayer-missing-{}", std::process::id()));
        assert!(crate::capture::recording_path(&missing).is_err());
        assert!(!missing.exists());
        assert!(validate(&std::env::current_exe().unwrap()).is_err());
    }
}
