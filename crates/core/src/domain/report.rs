//! The frame of a report. Its page is code from outside, so it lives apart from the app: its scripts
//! run, but reach no network, no storage and nothing of the window around it.

/// The start of the frame. The page comes later, in a message from the app, and keeps the policy.
pub const SHELL: &str = r#"<!doctype html><script>addEventListener("message",e=>{if(e.source!==parent)return;document.open();document.write(e.data);document.close()},{once:true})</script>"#;

pub const POLICY: &str = "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data:; form-action 'none'; base-uri 'none'";
