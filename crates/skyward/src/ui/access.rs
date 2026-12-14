//! A small, isolated event loop shared by startup and Settings. It has
//! neither the recovery socket nor the dispatcher that carries out work.
//! In particular, no answer is logged, dumped, or sent to Android.

use super::*;
use crate::access::{Outcome, Reply};
use skyward_ui::app::{AccessMethod, Prompt};
use skyward_ui::settings::Settings;

/// Passed by value into the regular pages. There is no saved session.
pub struct Granted {
    pub(super) settings: Kept,
    pub(super) method: Option<AccessMethod>,
    pub(super) display: Option<(Fonts, KmsSurface)>,
}

/// A restarted recovery can inherit a live port. Close it before reading
/// either file. Only a grant lets the caller serve USB or
/// consume the request in misc. A restart ends this run without a grant.
pub fn guard(cfg: &DeviceConfig, font: &Path, mono: &Path) -> Result<Option<Granted>> {
    skyward_sys::usb::set_adb(false);
    skyward_sys::usb::set_mtp(false);
    if ["sys.usb.config", "sys.usb.state"].iter().any(|name| skyward_sys::prop(name).is_some_and(|v| v != "none"))
        || skyward_sys::prop("init.svc.adbd").is_some_and(|v| v != "stopped")
    {
        skyward_sys::usb::set("none", Duration::from_secs(5))?;
    }
    let lock = settings::read_access();
    let kept = settings::read()?;
    if let Err(e) = &lock {
        skyward_sys::kmsg(&format!("recovery lock unreadable, continuing startup: {e:#}"))?;
    }
    let mut display = None;
    let outcome = crate::access::startup(lock, |lock| {
        let fonts = Fonts::load(font, 0, mono)?;
        let mut surface = open_surface()?;
        let (w, h) = surface.size();
        if cfg.touch.lock_module.is_some()
            && let Err(e) = settings::with_metadata(|| load_touch(cfg))
        {
            skyward_sys::kmsg(&format!("recovery lock: using hardware keys if touch is unavailable: {e:#}"))?;
        }
        let mut inputs = Inputs::open(w, h, cfg.touch.writes.clone())?;
        let mut backlight = Backlight::open().ok();
        let mut info = skyward_info::DeviceInfo::of_config(cfg, None);
        info.slot = skyward_vab::current_slot().unwrap_or_default();
        let mut panel = Panel {
            surface: &mut surface,
            inputs: &mut inputs,
            backlight: &mut backlight,
            fonts: &fonts,
            info: &mut info,
            density: cfg.display.density as f32 / 160.0,
            settings: kept.held(),
        };
        let result = panel.run(lock, None)?;
        if matches!(result, Outcome::Granted(_)) {
            // Keep the panel lit while preparing the partitions and the key
            // services. Do not carry answers or queued touches into the UI.
            let mut app = App::new(Screen::Home, w, h, panel.density);
            app.take_settings(kept.held(), None);
            surface.present(&app.preparing(&fonts))?;
            surface.settle()?;
            display = Some((fonts, surface));
        }
        Ok(result)
    })?;
    let Outcome::Granted(method) = outcome else { return Ok(None) };
    skyward_sys::usb::set_adb(kept.adb());
    Ok(Some(Granted { settings: kept, method, display }))
}

/// The lock runs before prepare(), even for fastbootd. Load only the
/// input driver here and release the temporary read-only mount before
/// super may be rewritten. A restarted service may already have it.
fn load_touch(cfg: &DeviceConfig) -> Result<()> {
    let Some(module) = &cfg.touch.lock_module else { return Ok(()) };
    if Path::new("/sys/module").join(module).is_dir() {
        return Ok(());
    }
    let slot = crate::booted_slot()?;
    let partition = "vendor_dlkm";
    let dir = skyward_modules::source_dir(partition)?;
    let mounted = mount::is_mount_point(&skyward_vab::mount_point(partition))?;
    if !mounted {
        skyward_vab::mount_one(slot, partition)?;
    }
    let loaded = skyward_modules::load(&[dir], std::slice::from_ref(module));
    if !mounted {
        skyward_vab::unmount_one(slot, partition)?;
    }
    loaded?;
    Ok(())
}

impl Pages<'_> {
    pub(super) fn refresh_access(&mut self) -> Result<()> {
        let method = match settings::read_access() {
            Ok(lock) => Some(crate::access::method(&lock)),
            Err(e) => {
                skyward_sys::kmsg(&format!("recovery lock unreadable: {e:#}"))?;
                None
            }
        };
        self.app.set_access_method(method);
        Ok(())
    }

    pub(super) fn change_access(&mut self, change: AccessMethod) -> Result<()> {
        // Checking the current credential already writes the attempt
        // counter. Do not even begin while another job owns /metadata.
        if self.metadata_busy() {
            self.app.access_busy(monotonic_ms());
            return Ok(());
        }
        let settings = self.app.settings();
        let mut panel = Panel {
            surface: &mut self.surface,
            inputs: &mut self.inputs,
            backlight: &mut self.backlight,
            fonts: &self.fonts,
            info: &mut self.info,
            density: self.cfg.display.density as f32 / 160.0,
            settings: Some(&settings),
        };
        let result = settings::read_access().and_then(|lock| panel.run(lock, Some(change)));
        let now = monotonic_ms();
        self.app.refresh();
        match result {
            Ok(Outcome::Saved) => self.app.access_saved(change, now),
            Ok(_) => {}
            Err(e) => {
                skyward_sys::kmsg(&format!("changing the recovery lock failed: {e:#}"))?;
                // A failed sync or remount can follow a successful rename.
                self.refresh_access()?;
                self.app.access_failed(now);
            }
        }
        Ok(())
    }
}

struct Panel<'a> {
    surface: &'a mut KmsSurface,
    inputs: &'a mut Inputs,
    backlight: &'a mut Option<Backlight>,
    fonts: &'a Fonts,
    info: &'a mut skyward_info::DeviceInfo,
    density: f32,
    settings: Option<&'a Settings>,
}

impl Panel<'_> {
    fn run(&mut self, lock: skyward_crypto::access::Lock, change: Option<AccessMethod>) -> Result<Outcome> {
        crate::access::run(lock, change, |prompt, keys, wrong, delay| self.ask(prompt, keys, wrong, delay), settings::write_access)
    }

    fn ask(&mut self, prompt: Prompt, keys: Keys, wrong: bool, delay: u64) -> Result<Reply> {
        ensure!(self.density > 0.0, "missing display density");
        let (w, h) = self.surface.size();
        let mut app = App::access(w, h, self.density, prompt, keys);
        app.take_settings(self.settings, None);
        if !self.inputs.has_panel() {
            app.touchscreen_missing();
        }
        let mut frame = Canvas::new(w, h);
        // Discard input queued while deriving a verifier or saving a file.
        self.inputs.read()?;
        let start = monotonic_ms();
        let startup = prompt == Prompt::Start;
        let mut read_at = start;
        if delay > 0 {
            app.held_off(delay, start);
        } else if wrong {
            app.unlock_failed(NotUnlocked::Wrong, start);
        }
        loop {
            let now = monotonic_ms();
            let mut effects = app.tick(now);
            for input in self.inputs.read()? {
                // A second tap in the same batch must not submit a code
                // behind a restart request that might be turned down.
                if effects.iter().any(|effect| matches!(effect, Effect::Reboot(_))) {
                    break;
                }
                effects.extend(match input {
                    Event::Touch(t, at) => {
                        if app.display_on() && matches!(t, Touch::Down(..)) {
                            app.frame(self.fonts, self.info);
                        }
                        app.touch(t, self.fonts, at)
                    }
                    Event::Key(k, true) => app.key(k, now),
                    Event::Key(k, false) => app.key_up(k, now),
                });
            }
            let light = app.panel(now);
            if light.is_some() {
                // The normal readings thread has not started yet. Retry
                // while the fuel gauge comes up and refresh only the bar.
                let mut changed = false;
                if startup && now >= read_at {
                    read_at = now + 2000;
                    if let Ok(Some(battery)) = skyward_info::battery_now()
                        && self.info.battery.as_ref() != Some(&battery)
                    {
                        self.info.battery = Some(battery);
                        changed = true;
                    }
                }
                if app.take_dirty() || changed || !self.surface.is_on() {
                    app.compose(&mut frame, self.fonts, self.info, "", now);
                    self.surface.present(&frame)?;
                }
            } else if self.surface.is_on() {
                frame.data.fill(0);
                self.surface.present(&frame)?;
                self.surface.settle()?;
                self.surface.rest()?;
            }
            if let Some(backlight) = self.backlight {
                backlight.show(light)?;
            }
            for effect in effects {
                match effect {
                    Effect::Answer(answer) if now - start >= delay => return Ok(Reply::Answer(answer)),
                    Effect::LeaveAccess if !startup => {
                        app.clear_answer();
                        return Ok(Reply::Cancelled);
                    }
                    Effect::Reboot(target) if startup => {
                        app.clear_answer();
                        let restart = crate::access::prepare_restart(target, &bcb::misc());
                        match restart.and_then(|power| power.map(skyward_sys::power).transpose()) {
                            Ok(Some(())) => return Ok(Reply::RestartRequested),
                            Ok(None) => app.access_reboot_blocked(now),
                            Err(e) => {
                                skyward_sys::kmsg(&format!("restart from the recovery lock failed: {e:#}"))?;
                                app.access_reboot_failed(now);
                            }
                        }
                        break;
                    }
                    _ => {}
                }
            }
            let timeout = app.deadline(now).map_or(1000, |at| at.saturating_sub(now).min(1000) as i32);
            wait(&[self.inputs.fd()], timeout)?;
        }
    }
}
