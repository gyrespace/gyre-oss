#![deny(missing_docs)]
//! Imported email: the models, the ports and the service that owns the
//! import policy.
//!
//! Gyre copies a person's most recent inbox messages from their mail
//! provider and shows them on the home page. Only what a list needs is
//! stored: sender, subject, a short snippet, the date and whether it is
//! unread.
//!
//! While the person's mailbox is connected (about an hour after each
//! sign-in) they can also open a message, whose text is fetched from the
//! provider on demand and never stored, and send a new one.
//!
//! HTTP lives in `emails_inbound`; the Gmail API and SQL live in
//! `emails_outbound`. This crate does no I/O and must not depend on either.

pub mod html;
pub mod images;
pub mod models;
pub mod ports;
pub mod service;
