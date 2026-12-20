/// Against a stand-in hub, which listens on a Unix socket.
#[cfg(unix)]
mod app_hub;
mod apps;
mod gh_choice;
#[cfg(unix)]
mod hub;
mod kept;
mod made_up;
mod rows;
mod sign_ins;
#[cfg(unix)]
mod stand_in;
