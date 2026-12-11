/*!
 * SOURCE OF TRUTH KEYWORDS: list_models, download_model, delete_model,
 *   get_model_status, ModelIdInput, re_prepare_after_download
 * WHAT:  The model manager: what is available, what is on disk, and downloading
 *        or removing it.
 * WHY:   Download is Exclusive so two concurrent calls cannot write the same
 *        partial file — resumable downloads share a `.part` path, and two
 *        writers to it would produce a file that hashes to nothing and looks
 *        like a corrupt server.
 * WHERE: Consumed by onboarding and the model manager in Settings.
 */

use tauri::State;

use crate::error::AppError;
use crate::ipc::context::{AppState, CommandContext};
use crate::ipc::factory::{execute, CommandSpec, Validate};
use crate::ports::models::ModelStatus;
use crate::registry::CapabilityKey;
use crate::types::{recommended_model_id, ModelId, ModelState};

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ModelReport {
    pub descriptor: crate::types::ModelDescriptor,
    pub state: ModelState,
    /// Absolute path, present only once the file is hash-verified.
    pub path: Option<String>,
    /// The model to suggest on THIS machine. See types::recommended_model_id.
    pub recommended: bool,
    /// The model the engine is running right now. See AppState::active_model.
    pub active: bool,
}

impl ModelReport {
    fn new(status: ModelStatus, recommended: Option<&ModelId>, active_model: &ModelId) -> Self {
        Self {
            recommended: recommended == Some(&status.descriptor.id),
            active: status.descriptor.id == *active_model,
            descriptor: status.descriptor,
            state: status.state,
            path: status.path.map(|p| p.to_string_lossy().into_owned()),
        }
    }
}

/**
 * SOURCE OF TRUTH KEYWORDS: recommendation, ModelReport_recommended
 * WHAT:  The model to suggest, from every listed model and the engine's
 *        measured speed on the model loaded now.
 * WHY:   Decided once per call over the whole list — the rule picks one model
 *        among all of them — rather than per row. The rule itself lives in
 *        types::recommended_model_id.
 * WHERE: list_models and get_model_status.
 */
fn recommendation(ctx: &CommandContext, statuses: &[ModelStatus]) -> Option<ModelId> {
    let capabilities = ctx.ports().engine.capabilities();
    let descriptors: Vec<_> = statuses.iter().map(|s| s.descriptor.clone()).collect();
    recommended_model_id(
        &descriptors,
        &ctx.state.active_model,
        capabilities.realtime_factor,
        capabilities.slow_hardware,
    )
}

const LIST: CommandSpec = CommandSpec::new("list_models", CapabilityKey::Models);

#[tauri::command]
#[specta::specta]
pub async fn list_models(state: State<'_, AppState>) -> Result<Vec<ModelReport>, AppError> {
    execute(&state, LIST, (), |ctx, ()| async move {
        let statuses = ctx.ports().models.list().await?;
        let recommended = recommendation(&ctx, &statuses);
        Ok(statuses
            .into_iter()
            .map(|status| ModelReport::new(status, recommended.as_ref(), &ctx.state.active_model))
            .collect())
    })
    .await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct ModelIdInput {
    pub model_id: ModelId,
}

impl Validate for ModelIdInput {
    fn validate(&self) -> Result<(), String> {
        if self.model_id.as_str().trim().is_empty() {
            return Err("A model is required.".into());
        }
        Ok(())
    }
}

const STATUS: CommandSpec = CommandSpec::new("get_model_status", CapabilityKey::Models);

#[tauri::command]
#[specta::specta]
pub async fn get_model_status(
    state: State<'_, AppState>,
    input: ModelIdInput,
) -> Result<ModelReport, AppError> {
    execute(&state, STATUS, input, |ctx, input| async move {
        // The recommendation compares every model, so it needs the whole list.
        let recommended = recommendation(&ctx, &ctx.ports().models.list().await?);
        let status = ctx.ports().models.status(&input.model_id).await?;
        Ok(ModelReport::new(
            status,
            recommended.as_ref(),
            &ctx.state.active_model,
        ))
    })
    .await
}

/// Downloads if absent, verifies by hash, and returns the verified path.
/// Progress arrives on the ModelDownloadProgress event, not from this call.
const DOWNLOAD: CommandSpec =
    CommandSpec::new("download_model", CapabilityKey::Models).exclusive();

#[tauri::command]
#[specta::specta]
pub async fn download_model(
    state: State<'_, AppState>,
    input: ModelIdInput,
) -> Result<String, AppError> {
    execute(&state, DOWNLOAD, input, |ctx, input| async move {
        let path = ctx.ports().models.ensure(&input.model_id).await?;
        // The engine was built around the active model's path at launch. On a
        // first run that file did not exist yet, so the launch warm-up gave up;
        // now it does, so warm the engine instead of waiting for a restart.
        if input.model_id == ctx.state.active_model {
            ctx.state.session_context().engine_announcer().spawn_prepare();
        }
        Ok(path.to_string_lossy().into_owned())
    })
    .await
}

const DELETE: CommandSpec = CommandSpec::new("delete_model", CapabilityKey::Models).exclusive();

#[tauri::command]
#[specta::specta]
pub async fn delete_model(
    state: State<'_, AppState>,
    input: ModelIdInput,
) -> Result<(), AppError> {
    execute(&state, DELETE, input, |ctx, input| async move {
        ctx.ports().models.delete(&input.model_id).await
    })
    .await
}
