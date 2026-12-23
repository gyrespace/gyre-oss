//! Prints the OpenAPI document to stdout. `just gen-api` writes it into
//! `apps/web` and regenerates the TypeScript client from it.

use api_service::api::openapi_doc::ApiDoc;
use utoipa::OpenApi;

fn main() -> anyhow::Result<()> {
    println!("{}", ApiDoc::openapi().to_pretty_json()?);
    Ok(())
}
