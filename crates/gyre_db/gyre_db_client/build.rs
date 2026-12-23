//! `sqlx::migrate!` compiles the migrations into the binary. Without this,
//! adding a migration file does not make Cargo rebuild, and the binary
//! keeps applying the old set while reporting success.

fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
