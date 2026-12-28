//! The Password Manager's core, shared by the Windows app (`backend/`) and
//! MYLE Passwords for phones (`backend/mobile/`): the vault and its
//! encryption, 2FA codes, passkeys, imports, website icons, and keeping the
//! vault the same on every device through the account (Supabase).
//!
//! Nothing here touches the operating system beyond files and the network;
//! each app brings its own storage for the account's session, its clipboard
//! and its unlock with Windows Hello or biometrics.

pub mod account;
pub mod activity;
pub mod aliases;
pub mod cell;
pub mod crypto;
pub mod devices;
pub mod emergency;
pub mod files;
pub mod generator;
pub mod http;
pub mod icons;
pub mod import;
pub mod kinds;
pub mod leaks;
pub mod lookalike;
mod merge;
pub mod change;
pub mod passkeys;
pub mod people;
pub mod qr;
pub mod sealing;
pub mod share;
pub mod sharing;
mod shelf;
pub mod sites;
pub mod spaces;
pub mod ssh;
mod store;
pub mod strength;
pub mod sync;
pub mod totp;
pub mod vault;

pub use cell::VaultCell;
