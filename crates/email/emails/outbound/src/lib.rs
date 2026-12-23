#![deny(missing_docs)]
//! Part of `emails`: the outbound adapters behind the core's ports. Gmail is
//! the mail provider; emails and import records are stored in GyreDB, with
//! email content encrypted before it is written; the keys to connected
//! mailboxes are held in memory; images that emails refer to are fetched
//! from their senders' servers over HTTP.

pub mod gmail;
pub mod images;
pub mod memory;
pub mod pg;
