#![deny(missing_docs)]
//! Part of `auth`: the outbound adapters behind the core's ports. Google is
//! the identity provider; accounts, sessions and profile pictures are stored
//! in GyreDB; uploaded pictures are processed with the `image` library.

pub mod avatars;
pub mod google;
pub mod pg;
