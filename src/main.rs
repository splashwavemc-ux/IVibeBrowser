#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod audio;
mod browser;
mod db;
mod download;
mod ui;
/// mimalloc вместо системного аллокатора Windows: заметно меньше
/// фрагментация кучи и RSS в долгих сессиях (многопоточные tokio +
/// WebView2-обёртки), без изменения поведения и скорости.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;
use anyhow::Result;
use browser::Browser;
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tao::{
    event::{ElementState, Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    keyboard::KeyCode,
    window::WindowId,
};
#[derive(Debug)]
enum Msg {
    Command(WindowId, String, Value),
    Update(WindowId, &'static str, Value),
    ApplyTranslate(WindowId, String, String),
}
type Proxy = EventLoopProxy<Msg>;
/// Первый http(s)-URL в аргументах запуска: Windows передаёт его сюда,
/// когда SplashWaveMC выбран браузером по умолчанию и ссылку открыли
/// извне (Telegram, мессенджер, почта). Раньше аргументы игнорировались.
fn external_url() -> Option<String> {
    std::env::args()
        .skip(1)
        .find(|a| a.starts_with("http://") || a.starts_with("https://"))
}
fn main() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let db = db::Db::new()?;
    let el = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = el.create_proxy();
    let first = Browser::new(&el, proxy.clone(), false, "Основной".into(), &db, external_url())?;
    let mut windows = HashMap::from([(first.window.id(), first)]);
    let mut tick = Instant::now();
    el.run(move |event, target, flow| {
        if tick <= Instant::now() {
            for b in windows.values_mut() {
                b.discard()
            }
            tick = Instant::now() + Duration::from_secs(10)
        }
        *flow = ControlFlow::WaitUntil(tick);
        match event {
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                windows.remove(&window_id);
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if let Some(b) = windows.get_mut(&window_id) {
                    b.update_layout();
                    // В fullscreen геометрию подтверждает Win32 (rcMonitor):
                    // DWM/Alt+Tab не должны сжимать окно.
                    b.reassert_fullscreen()
                }
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Focused(_),
                ..
            } => {
                // Потеря/возврат фокуса в fullscreen (Alt+Tab):
                // переподтверждаем геометрию окна по rcMonitor.
                if let Some(b) = windows.get_mut(&window_id) {
                    b.reassert_fullscreen()
                }
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CursorMoved { position, .. },
                ..
            } => {
                if let Some(b) = windows.get_mut(&window_id) {
                    b.maybe_focus_hover(position.x, position.y)
                }
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::KeyboardInput { event, .. },
                ..
            } => {
                // F11 на уровне окна tao (в дополнение к JS-перехвату
                // внутри страниц): ручной полноэкранный режим по
                // геометрии монитора. Дебаунс внутри toggle_fullscreen
                // спасает от двойного срабатывания, если событие
                // прилетит и сюда, и из JS одновременно.
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && matches!(event.physical_key, KeyCode::F11)
                {
                    if let Some(b) = windows.get_mut(&window_id) {
                        b.toggle_fullscreen()
                    }
                }
            }
            Event::UserEvent(Msg::ApplyTranslate(id, key, script)) => {
                if let Some(b) = windows.get_mut(&id) {
                    b.apply_translate(&key, &script)
                }
            }
            Event::UserEvent(Msg::Update(id, k, v)) => {
                if let Some(b) = windows.get_mut(&id) {
                    b.receive(k, v)
                }
            }
            Event::UserEvent(Msg::Command(id, cmd, data)) => match cmd.as_str() {
                "window" => {
                    let private = data == true;
                    let profile = data.as_str().unwrap_or("Основной").to_owned();
                    match Browser::new(target, proxy.clone(), private, profile, &db, None) {
                        Ok(b) => {
                            windows.insert(b.window.id(), b);
                        }
                        Err(e) => eprintln!("{e}"),
                    }
                }
                "close" => {
                    windows.remove(&id);
                }
                "exit" => windows.clear(),
                _ => {
                    if let Some(b) = windows.get_mut(&id) {
                        if let Err(e) = b.command(&cmd, &data, &db) {
                            b.receive("info", Value::String(e.to_string()))
                        }
                    }
                }
            },
            _ => {}
        }
        if windows.is_empty() {
            *flow = ControlFlow::Exit
        }
    })
}
