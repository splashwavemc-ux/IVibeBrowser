#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod audio;
mod browser;
mod db;
mod download;
mod ui;
use anyhow::Result;
use browser::Browser;
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::WindowId,
};
#[derive(Debug)]
enum Msg {
    Command(WindowId, String, Value),
    Update(WindowId, &'static str, Value),
}
type Proxy = EventLoopProxy<Msg>;
fn main() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let db = db::Db::new()?;
    let el = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = el.create_proxy();
    let first = Browser::new(&el, proxy.clone(), false, "Основной".into(), &db)?;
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
                let mut is_menu = false;
                for b in windows.values_mut() {
                    if b.is_menu_window(window_id) {
                        b.menu_lost_focus();
                        is_menu = true;
                        break;
                    }
                }
                if !is_menu {
                    windows.remove(&window_id);
                }
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Focused(focused),
                ..
            } => {
                for b in windows.values_mut() {
                    if b.is_menu_window(window_id) {
                        if focused {
                            b.menu_focus(true);
                        } else {
                            b.menu_lost_focus();
                        }
                        break;
                    }
                }
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Resized(_)
                | WindowEvent::Moved(_)
                | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if let Some(b) = windows.get(&window_id) {
                    b.layout()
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
                    match Browser::new(target, proxy.clone(), private, profile, &db) {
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
                        if let Err(e) = b.command(&cmd, &data, &db, target) {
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
