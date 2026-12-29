use super::{App, Page, WorkResult};
use cart::{choose, updates as service};

#[derive(Default)]
pub struct Updates {
    pub automatic: Option<Result<bool, String>>,
    pub checking: bool,
    pub manual: bool,
    pub saving: bool,
    pub notice: Option<service::Release>,
    pub current: bool,
}

pub(super) enum Reply {
    Preference(Result<bool, String>),
    Automatic(Option<service::Release>),
    Manual(Result<Option<service::Release>, String>),
    Saved(bool, Result<(), String>),
    Skipped(Result<(), String>),
}

impl App {
    pub(super) fn check_cart_updates(&mut self, manual: bool) {
        if self.updates.checking {
            return;
        }
        self.updates.checking = true;
        self.updates.manual = manual;
        if manual {
            self.updates.current = false;
        }
        let load_preference = self.updates.automatic.is_none();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            if load_preference {
                let _ = sender.send(WorkResult::CartUpdate(Reply::Preference(
                    service::automatic_enabled(),
                )));
            }
            let reply = if manual {
                Reply::Manual(service::manual_gui())
            } else {
                Reply::Automatic(service::automatic_gui())
            };
            let _ = sender.send(WorkResult::CartUpdate(reply));
        });
    }

    pub(super) fn toggle_cart_updates(&mut self) {
        let Some(Ok(enabled)) = self.updates.automatic else {
            return;
        };
        if self.updates.saving {
            return;
        }
        self.updates.saving = true;
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(WorkResult::CartUpdate(Reply::Saved(
                !enabled,
                service::set_automatic(!enabled),
            )));
        });
    }

    pub(super) fn skip_cart_release(&mut self) {
        let Some(release) = self.updates.notice.clone() else {
            return;
        };
        if self.updates.saving || self.updates.manual {
            return;
        }
        self.updates.saving = true;
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(WorkResult::CartUpdate(Reply::Skipped(service::skip(
                &release,
            ))));
        });
    }

    pub(super) fn open_cart_release(&mut self) {
        use super::super::paint::wide;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

        if let Some(release) = &self.updates.notice {
            let page = wide(&release.page());
            let opened = unsafe {
                ShellExecuteW(
                    null_mut(),
                    null(),
                    page.as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                )
            } as isize;
            if opened <= 32 {
                self.feedback(
                    choose("Could not open the release page", "无法打开版本发布页面"),
                    true,
                );
            }
        }
    }

    pub(super) fn receive_cart_update(&mut self, reply: Reply) {
        match reply {
            Reply::Preference(preference) => self.updates.automatic = Some(preference),
            Reply::Automatic(notice) => {
                self.updates.checking = false;
                if self
                    .updates
                    .automatic
                    .as_ref()
                    .is_some_and(|result| matches!(result, Ok(true)))
                {
                    self.updates.notice = notice;
                }
            }
            Reply::Manual(result) => {
                self.updates.checking = false;
                self.updates.manual = false;
                match result {
                    Ok(release) => {
                        self.updates.current = release.is_none();
                        self.updates.notice = release;
                    }
                    Err(error) if self.page == Page::Settings && self.modal.is_none() => {
                        self.show_settings_report(
                            choose("Cart update check", "Cart 更新检查"),
                            vec![error],
                        );
                    }
                    Err(error) => self.feedback(error, true),
                }
            }
            Reply::Saved(enabled, result) => {
                self.updates.saving = false;
                match result {
                    Ok(()) => {
                        self.updates.automatic = Some(Ok(enabled));
                        if enabled && self.updates.notice.is_none() {
                            self.check_cart_updates(false);
                        } else if !enabled {
                            self.updates.notice = None;
                        }
                    }
                    Err(error) => self.feedback(error, true),
                }
            }
            Reply::Skipped(result) => {
                self.updates.saving = false;
                match result {
                    Ok(()) => self.updates.notice = None,
                    Err(error) => self.feedback(error, true),
                }
            }
        }
    }
}
