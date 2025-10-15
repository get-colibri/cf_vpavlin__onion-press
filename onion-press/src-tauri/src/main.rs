#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::async_runtime;
use tauri::window;
use tauri::Manager;
use tauri_plugin_shell::ShellExt;
use tauri_plugin_shell::process::{CommandEvent, CommandChild};
use std::fs::read_to_string;
use std::thread;
use std::time::Duration;
use tauri::Emitter;

fn main() {
    let tor_pid = Arc::new(Mutex::new(0));
    let child = Arc::new(Mutex::new(None));

    let tor_pid_setup = Arc::clone(&tor_pid);
    let child_setup = Arc::clone(&child);

    tauri::Builder::default()
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .setup(move |app| {
            let app_handle = app.handle();
            let home_dir = app.path().home_dir().unwrap();
            let torrc_path = app.path().resolve("resources/torrc", tauri::path::BaseDirectory::Resource)?;
            let ghost_path = app.path().resolve("resources/ghost-sidecar", tauri::path::BaseDirectory::Resource)?;
            let hidden_dir = "/tmp/tor_hidden_service".parse::<PathBuf>().unwrap();
            let hostname_path = hidden_dir.join("hostname");

            let tor_pid = Arc::clone(&tor_pid_setup);
            let child = Arc::clone(&child_setup);

            let app_handle_spawn = app_handle.clone();
            async_runtime::spawn(async move {
                let app_handle = app_handle_spawn;
                let tor_pid = tor_pid;
                let child = child;
                // Create the data directory if it doesn't exist
                let data_dir = format!("{}/.onionpress/", home_dir.to_string_lossy());
                std::fs::create_dir_all(&data_dir).expect("Failed to create data directory");

                // Start Tor first (e.g., with flags for local mode)
                let (mut rx, mut child_process) = match app_handle.shell().sidecar("tor") {
                    Ok(command) => match command
                        .arg("-f")
                        .arg(torrc_path)
                        .spawn() {
                            Ok((rx, child)) => (rx, child),
                            Err(e) => {
                                eprintln!("Failed to start Tor process: {}", e);
                                return;
                            }
                        },
                    Err(e) => {
                        eprintln!("Failed to create Tor sidecar: {}", e);
                        return;
                    }
                };

                // Get the PID before moving child_process
                let child_pid = child_process.pid();
                
                // Store child in mutex
                {
                    let mut child_guard = child.lock().unwrap();
                    *child_guard = Some(child_process);
                }
                
                // Store PID in mutex
                {
                    let mut tor_pid_guard = tor_pid.lock().unwrap();
                    *tor_pid_guard = child_pid;
                }

                println!("Started Tor with PID {}", child_pid);

                let mut bootstrapped = false;
                while let Some(event) = rx.recv().await {
                    if let CommandEvent::Stdout(line_bytes) = event {
                        let line = String::from_utf8_lossy(&line_bytes);
                        if let Err(e) = app_handle.emit("message", format!("'{}'", line)) {
                            eprintln!("Failed to emit message: {}", e);
                        }
                        println!("{}", line);
                        
                        // Write to stdin
                        {
                            let mut child_guard = child.lock().unwrap();
                            if let Some(ref mut c) = *child_guard {
                                let _ = c.write("message from Rust\n".as_bytes());
                            }
                        }
                        
                        if line.contains("Bootstrapped 100%") {
                            bootstrapped = true;
                            // Wait a bit for hostname file to be written
                            thread::sleep(Duration::from_secs(5));
                            break;
                        }
                    }
                }

                if bootstrapped {
                    // Read onion address
                    if let Ok(onion_address) = read_to_string(&hostname_path) {
                        let addr = onion_address.trim().to_string();
                        println!("Onion address: {}", addr);
                        if let Err(e) = app_handle.emit("onion-address", addr) {
                            eprintln!("Failed to emit onion address: {}", e);
                        }
                    } else {
                        eprintln!("Failed to read hostname file");
                    }
                }

                // Start Ghost CLI
                if let Ok(command) = app_handle.shell().sidecar("ghost-cli") {
                    if let Err(e) = command
                        .arg("start")
                        .arg("-d")
                        .arg(ghost_path)
                        .spawn() {
                            eprintln!("Failed to start Ghost CLI process: {}", e);
                        }
                } else {
                    eprintln!("Failed to create Ghost CLI sidecar");
                }
            });
            Ok(())
        })
        .on_window_event({
            let tor_pid = Arc::clone(&tor_pid);
            let child = Arc::clone(&child);
            move |window, event| match event {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    println!("Window close requested, stopping sidecars...");
                    let handle = window.app_handle();
                    let ghost_path = window.app_handle().path().resolve("resources/ghost-sidecar", tauri::path::BaseDirectory::Resource).unwrap();

                    let tor_pid_value = *tor_pid.lock().unwrap();
                    println!("Stopping Tor (pid {})", tor_pid_value);
                    // Take ownership of the child process from the mutex
                    let mut child_guard = child.lock().unwrap();
                    if let Some(c) = child_guard.take() {
                        if let Err(e) = c.kill() {
                            eprintln!("Failed to kill Tor process: {}", e);
                        }
                    }
                    println!("Stopping Ghost CLI {}", ghost_path.to_string_lossy());
                    let _ = handle.shell().sidecar("ghost-cli").unwrap()
                        .arg("stop")
                        .arg("-d")
                        .arg(&ghost_path)
                        .spawn();
                    
                    thread::sleep(Duration::from_secs(5));
                    window.app_handle().exit(0);
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}