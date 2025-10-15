// src/main.js (or wherever your JS entry is; bundle if needed)
(async function() {
    // Check if Tauri is available (for dev vs prod)
    if (window.__TAURI__) {
        const { event } = window.__TAURI__;

        // Listen for the 'onion-address' event from Rust backend
        event.listen('onion-address', (payload) => {
            const statusEl = document.getElementById('status');
            const addressEl = document.getElementById('onion-address');
            const errorEl = document.getElementById('error');

            if (payload) {
                statusEl.textContent = 'Tor Onion Service Ready!';
                addressEl.textContent = `Your Onion Address: ${payload.payload}`;
                errorEl.textContent = ''; // Clear any errors
            } else {
                errorEl.textContent = 'Failed to retrieve onion address.';
            }
        });

        event.listen('message', (payload) => {
            const logEl = document.getElementById('log');
            if (logEl) {
                logEl.textContent += payload.payload + '\n';
            }
        })

        // Optional: Emit a custom event or invoke a command if Tor isn't auto-started
        // For example, if you have a 'start_tor' command in Rust:
        // const { invoke } = window.__TAURI__.core;
        // await invoke('start_tor');

    } else {
        console.error('Tauri API not found. Running in browser dev mode?');
        document.getElementById('status').textContent = 'Tauri not detected.';
    }
})();