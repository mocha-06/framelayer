use crate::resolution::Resolution;
use eframe::egui::Theme;
use objc2::AnyThread;
use objc2_foundation::{NSString, NSUserDefaults};

pub const FRAME_RATES: [u32; 3] = [30, 60, 120];
const RESOLUTION_KEY: &str = "FrameLayerResolution";
const FPS_KEY: &str = "FrameLayerCaptureFps";
const LIGHT_KEY: &str = "FrameLayerLightTheme";

const MIGRATED: &str = "FrameLayerPreferencesMigratedV1";

fn migrate(defaults: &NSUserDefaults, legacy: &NSUserDefaults) {
    let marker = NSString::from_str(MIGRATED);
    if defaults.boolForKey(&marker) {
        return;
    }
    let copy = |key: &str, previous: &str| {
        let key = NSString::from_str(key);
        if defaults.objectForKey(&key).is_some() {
            return;
        }
        let previous = NSString::from_str(previous);
        if let Some(value) = defaults
            .objectForKey(&previous)
            .or_else(|| legacy.objectForKey(&previous))
        {
            // SAFETY: NSUserDefaults returns property-list values, retained for this call.
            unsafe { defaults.setObject_forKey(Some(&value), &key) };
        }
    };
    copy(RESOLUTION_KEY, "RustStudioResolution");
    copy(FPS_KEY, "RustStudioCaptureFps");
    copy(LIGHT_KEY, "RustStudioLightTheme");
    copy(crate::destination::KEY, crate::destination::KEY);
    for index in 0..3 {
        let key = scene_key(index);
        copy(&key, &key);
    }
    defaults.setBool_forKey(true, &marker);
}

pub struct Settings {
    pub theme: Theme,
    pub fps: u32,
    pub resolution: Resolution,
}

impl Settings {
    pub fn load() -> Self {
        let defaults = NSUserDefaults::standardUserDefaults();
        if let Some(previous) = NSUserDefaults::initWithSuiteName(
            NSUserDefaults::alloc(),
            Some(&NSString::from_str("rust-studio")),
        ) {
            migrate(&defaults, &previous);
        }
        let stored = defaults.integerForKey(&NSString::from_str(FPS_KEY));
        let fps = FRAME_RATES
            .into_iter()
            .find(|&rate| rate as isize == stored)
            .unwrap_or(30);
        let theme = if defaults.boolForKey(&NSString::from_str(LIGHT_KEY)) {
            Theme::Light
        } else {
            Theme::Dark
        };
        let resolution = Resolution::from_preference(
            defaults.integerForKey(&NSString::from_str(RESOLUTION_KEY)),
        );
        Self {
            theme,
            fps,
            resolution,
        }
    }

    pub fn save_theme(&self) {
        NSUserDefaults::standardUserDefaults()
            .setBool_forKey(self.theme == Theme::Light, &NSString::from_str(LIGHT_KEY));
    }

    pub fn save_resolution(&self) {
        NSUserDefaults::standardUserDefaults().setInteger_forKey(
            self.resolution as isize,
            &NSString::from_str(RESOLUTION_KEY),
        );
    }

    pub fn save_fps(&self) {
        NSUserDefaults::standardUserDefaults()
            .setInteger_forKey(self.fps as isize, &NSString::from_str(FPS_KEY));
    }
}

fn scene_key(index: usize) -> String {
    format!("FrameLayerSceneName{index}")
}

pub fn scene_name(index: usize) -> Option<String> {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(&scene_key(index)))
        .map(|v| v.to_string())
        .filter(|s| !s.is_empty())
}

pub fn save_scene_name(index: usize, name: &str) {
    let key = NSString::from_str(&scene_key(index));
    let value = NSString::from_str(name);
    // SAFETY: NSString is a valid property-list value and both references live through the call.
    unsafe { NSUserDefaults::standardUserDefaults().setObject_forKey(Some(&value), &key) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_preserves_new_values_and_does_not_restore_reset_settings() {
        let suite = |name: &str| {
            let id = NSString::from_str(&format!("FrameLayer.Test.{name}.{}", std::process::id()));
            let prefs =
                NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&id)).unwrap();
            prefs.removePersistentDomainForName(&id);
            (prefs, id)
        };
        let (old, old_id) = suite("Previous");
        let (new, new_id) = suite("Current");
        let key = NSString::from_str;
        old.setInteger_forKey(120, &key("RustStudioCaptureFps"));
        old.setBool_forKey(true, &key("RustStudioLightTheme"));
        new.setBool_forKey(false, &key(LIGHT_KEY));
        new.setInteger_forKey(720, &key("RustStudioResolution"));
        let scene = key(&scene_key(2));
        let folder = key(crate::destination::KEY);
        // SAFETY: NSString values are valid property-list objects.
        unsafe {
            old.setObject_forKey(Some(&key("資料")), &scene);
            old.setObject_forKey(Some(&key("/tmp")), &folder);
        }
        migrate(&new, &old);
        assert_eq!(new.integerForKey(&key(FPS_KEY)), 120);
        assert_eq!(new.integerForKey(&key(RESOLUTION_KEY)), 720);
        assert!(!new.boolForKey(&key(LIGHT_KEY)));
        assert_eq!(new.stringForKey(&scene).unwrap().to_string(), "資料");
        assert_eq!(new.stringForKey(&folder).unwrap().to_string(), "/tmp");
        new.removeObjectForKey(&folder);
        migrate(&new, &old);
        assert!(new.objectForKey(&folder).is_none());
        old.removePersistentDomainForName(&old_id);
        new.removePersistentDomainForName(&new_id);
    }
}
