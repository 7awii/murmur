/*!
 * SOURCE OF TRUTH KEYWORDS: list_dictionary, create_dictionary_entry,
 *   update_dictionary_entry, delete_dictionary_entry, DictionaryEntryInput,
 *   plan_write, WritePlan, duplicate_entry
 * WHAT:  CRUD over the custom vocabulary.
 * WHY:   The highest value-per-line feature in the app: every user has twenty
 *        terms the model gets wrong, and fixing them fixes most of what people
 *        experience as accuracy. Validation is strict about empty patterns
 *        because an empty pattern would match everywhere and corrupt every
 *        transcript.
 *
 *        Adding never fails because the term exists. The same pattern (case
 *        ignored where its match kind ignores case) with the same replacement
 *        is UNCHANGED — the user is told it is already there. The same pattern
 *        with a different replacement UPDATES that entry rather than adding a
 *        second one: the newest correction is the user's current intent, and
 *        two entries for one heard term would fight, the winner decided by
 *        row order rather than by the user. A disabled exact match is
 *        re-enabled (UPDATED), since adding it again means "use this".
 * WHERE: Consumed by the Dictionary section of Settings and by the chat's
 *        WordCorrection.
 */

use tauri::State;

use crate::error::AppError;
use crate::ipc::context::AppState;
use crate::ipc::factory::{execute, CommandSpec, Validate};
use crate::registry::CapabilityKey;
use crate::services::dictionary;
use crate::telemetry::now_ms;
use crate::types::{DictionaryEntry, DictionaryId, DictionaryWrite, DictionaryWriteOutcome, MatchKind};

/// Long enough for a product name, short enough that it cannot be a paragraph.
const MAX_TERM_LEN: usize = 120;

const LIST: CommandSpec = CommandSpec::new("list_dictionary", CapabilityKey::Dictionary);

#[tauri::command]
#[specta::specta]
pub async fn list_dictionary(
    state: State<'_, AppState>,
) -> Result<Vec<DictionaryEntry>, AppError> {
    execute(&state, LIST, (), |ctx, ()| async move {
        dictionary::list_entries(ctx.db())
    })
    .await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct CreateDictionaryEntryInput {
    pub pattern: String,
    pub replacement: String,
    pub match_kind: MatchKind,
}

impl Validate for CreateDictionaryEntryInput {
    fn validate(&self) -> Result<(), String> {
        if self.pattern.trim().is_empty() {
            return Err("Enter the word Murmur keeps getting wrong.".into());
        }
        if self.replacement.trim().is_empty() {
            return Err("Enter what it should say instead.".into());
        }
        if self.pattern.len() > MAX_TERM_LEN || self.replacement.len() > MAX_TERM_LEN {
            return Err(format!("Keep entries under {MAX_TERM_LEN} characters."));
        }
        Ok(())
    }
}

const CREATE: CommandSpec =
    CommandSpec::new("create_dictionary_entry", CapabilityKey::Dictionary).exclusive();

/**
 * SOURCE OF TRUTH KEYWORDS: WritePlan, plan_write
 * WHAT:  The entry an add collides with (if any) + the new replacement -> what
 *        to do. Pure, so the duplicate rule in the header is tested directly.
 */
#[derive(Debug, PartialEq, Eq)]
enum WritePlan {
    Create,
    Update(DictionaryId),
    Keep(DictionaryId),
}

fn plan_write(existing: Option<&DictionaryEntry>, replacement: &str) -> WritePlan {
    match existing {
        None => WritePlan::Create,
        Some(entry) if entry.enabled && entry.replacement == replacement => {
            WritePlan::Keep(entry.id.clone())
        }
        Some(entry) => WritePlan::Update(entry.id.clone()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn create_dictionary_entry(
    state: State<'_, AppState>,
    input: CreateDictionaryEntryInput,
) -> Result<DictionaryWrite, AppError> {
    execute(&state, CREATE, input, |ctx, input| async move {
        let pattern = input.pattern.trim();
        let replacement = input.replacement.trim();
        let kind = input.match_kind;
        let existing = dictionary::find_entry(ctx.db(), pattern, kind, kind.ignores_case())?;
        Ok(match plan_write(existing.as_ref(), replacement) {
            WritePlan::Create => DictionaryWrite {
                id: dictionary::create_entry(ctx.db(), pattern, replacement, kind, now_ms())?,
                outcome: DictionaryWriteOutcome::Added,
            },
            WritePlan::Update(id) => {
                dictionary::update_entry(ctx.db(), &id, replacement, kind, true)?;
                DictionaryWrite { id, outcome: DictionaryWriteOutcome::Updated }
            }
            WritePlan::Keep(id) => DictionaryWrite { id, outcome: DictionaryWriteOutcome::Unchanged },
        })
    })
    .await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct UpdateDictionaryEntryInput {
    pub id: DictionaryId,
    pub replacement: String,
    pub match_kind: MatchKind,
    pub enabled: bool,
}

impl Validate for UpdateDictionaryEntryInput {
    fn validate(&self) -> Result<(), String> {
        if self.replacement.trim().is_empty() {
            return Err("Enter what it should say instead.".into());
        }
        if self.replacement.len() > MAX_TERM_LEN {
            return Err(format!("Keep entries under {MAX_TERM_LEN} characters."));
        }
        Ok(())
    }
}

const UPDATE: CommandSpec =
    CommandSpec::new("update_dictionary_entry", CapabilityKey::Dictionary).exclusive();

#[tauri::command]
#[specta::specta]
pub async fn update_dictionary_entry(
    state: State<'_, AppState>,
    input: UpdateDictionaryEntryInput,
) -> Result<(), AppError> {
    execute(&state, UPDATE, input, |ctx, input| async move {
        dictionary::update_entry(
            ctx.db(),
            &input.id,
            input.replacement.trim(),
            input.match_kind,
            input.enabled,
        )
    })
    .await
}

#[derive(Debug, serde::Deserialize, specta::Type)]
pub struct DeleteDictionaryEntryInput {
    pub id: DictionaryId,
}

impl Validate for DeleteDictionaryEntryInput {
    fn validate(&self) -> Result<(), String> {
        Ok(())
    }
}

const DELETE: CommandSpec =
    CommandSpec::new("delete_dictionary_entry", CapabilityKey::Dictionary).exclusive();

#[tauri::command]
#[specta::specta]
pub async fn delete_dictionary_entry(
    state: State<'_, AppState>,
    input: DeleteDictionaryEntryInput,
) -> Result<(), AppError> {
    execute(&state, DELETE, input, |ctx, input| async move {
        dictionary::delete_entry(ctx.db(), &input.id)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(replacement: &str, enabled: bool) -> DictionaryEntry {
        DictionaryEntry {
            id: DictionaryId(7),
            pattern: "murmer".into(),
            replacement: replacement.into(),
            match_kind: MatchKind::Word,
            enabled,
            used_at: None,
        }
    }

    #[test]
    fn a_new_term_is_created() {
        assert_eq!(plan_write(None, "Murmur"), WritePlan::Create);
    }

    #[test]
    fn the_same_pair_again_is_a_no_op() {
        assert_eq!(plan_write(Some(&entry("Murmur", true)), "Murmur"), WritePlan::Keep(DictionaryId(7)));
    }

    #[test]
    fn the_same_term_with_a_new_correction_updates_it() {
        assert_eq!(plan_write(Some(&entry("Murmur", true)), "Murmur app"), WritePlan::Update(DictionaryId(7)));
    }

    #[test]
    fn adding_a_disabled_pair_again_re_enables_it() {
        assert_eq!(plan_write(Some(&entry("Murmur", false)), "Murmur"), WritePlan::Update(DictionaryId(7)));
    }
}
