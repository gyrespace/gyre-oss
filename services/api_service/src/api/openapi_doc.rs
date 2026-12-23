//! The OpenAPI document. `apps/web`'s API client is generated from it, so
//! every public route must be listed here.

use utoipa::OpenApi;

/// The API as the browser sees it: every path is served under `/api`.
#[derive(OpenApi)]
#[openapi(
    info(title = "Gyre API", description = "HTTP API of the Gyre web application."),
    servers((url = "/api")),
    paths(
        crate::health::health_handler,
        crate::version::get_version,
        auth_inbound::axum_router::google_login,
        auth_inbound::axum_router::google_callback,
        auth_inbound::axum_router::current_user,
        auth_inbound::axum_router::update_profile,
        auth_inbound::axum_router::set_avatar,
        auth_inbound::axum_router::get_avatar,
        auth_inbound::axum_router::remove_avatar,
        auth_inbound::axum_router::delete_account,
        auth_inbound::axum_router::logout,
        auth_inbound::axum_router::app_login,
        auth_inbound::axum_router::app_token,
        emails_inbound::axum_router::get_inbox,
        emails_inbound::axum_router::get_folders,
        emails_inbound::axum_router::get_labels,
        emails_inbound::axum_router::get_mailbox_access,
        emails_inbound::axum_router::get_email,
        emails_inbound::axum_router::get_thread,
        emails_inbound::axum_router::get_email_html,
        emails_inbound::axum_router::get_email_image,
        emails_inbound::axum_router::mark_emails_read,
        emails_inbound::axum_router::mark_unread,
        emails_inbound::axum_router::star,
        emails_inbound::axum_router::unstar,
        emails_inbound::axum_router::trash,
        emails_inbound::axum_router::send_email,
        notes_inbound::axum_router::list_notes,
        notes_inbound::axum_router::create_note,
        notes_inbound::axum_router::delete_note,
    )
)]
pub struct ApiDoc;
