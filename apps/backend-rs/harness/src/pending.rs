//! The cards waiting for a click, as the loop puts them in and takes them out
//! (the store itself is `ports::PendingStore`).

use super::*;

// ---------------------------------------------------------------------------
// サーバー側 pending operation ストア
//
// AI が作成した確認待ち操作はここに登録し、承認エンドポイントは
// クライアントが送ってきた operation JSON ではなく、登録済みの内容だけを
// 実行する。expected_sha256 等の安全項目をクライアント側で改変できない
// ようにするための仕組み。
// ---------------------------------------------------------------------------

/// Cards one user may have waiting at once. Counted per user, so one user's
/// cards never push out anyone else's (security-review-fixes-2026-10-06.md SR-65);
/// past it, the user's own oldest go.
pub const MAX_PENDING_OPERATIONS_PER_USER: i64 = 200;

/// 確認待ち操作を登録する。SQLite の `ai_chat_pending_operations` に置くので、
/// バックエンドを再起動しても、開き直した会話のカードから実行できる
/// (ai-chat-session-storage-remaining-2026-09-28.md)。
pub fn register_pending_operation(
    state: &ChatContext,
    pending: &Value,
    uid: u32,
    session_id: Option<&str>,
) {
    let Some(operation_id) = field_str(pending, "operation_id") else {
        return;
    };
    if let Err(error) = state.pending.put(
        operation_id,
        uid,
        session_id,
        pending,
        state.chat.deployment.pending_ttl().as_secs().min(i64::MAX as u64) as i64,
        MAX_PENDING_OPERATIONS_PER_USER,
    ) {
        tracing::warn!(%error, operation_id, "AI chat: registering an approval card failed");
    }
}

/// 取り出した確認待ち操作と、それを出した会話 (会話に結び付かないものは None)。
#[derive(Debug, Clone)]
pub struct TakenOperation {
    pub operation: Value,
    pub session_id: Option<String>,
}

/// 登録済みの pending operation を取り出す(取り出した時点でストアから消える)。
/// 実行に失敗した場合は `restore_pending_operation` で戻せる。
pub fn take_pending_operation(
    state: &ChatContext,
    operation_id: &str,
    uid: u32,
) -> Result<TakenOperation, String> {
    take_pending_in(&*state.pending, state.chat.deployment.pending_ttl().as_secs().min(i64::MAX as u64) as i64, operation_id, uid)
}

/// [`take_pending_operation`] over the cards' store of an app that holds it
/// itself, for a card that lives `ttl_secs`.
pub fn take_pending_in(store: &dyn PendingStore, ttl_secs: i64, operation_id: &str, uid: u32) -> Result<TakenOperation, String> {
    let operation_id = operation_id.trim();
    if operation_id.is_empty() {
        return Err("operation_id がありません。".to_string());
    }
    use super::ports::PendingTake;
    match store.take(operation_id, uid, ttl_secs) {
        Ok(PendingTake::Found { operation, session_id }) => Ok(TakenOperation { operation, session_id }),
        Ok(PendingTake::Missing) => Err(
            "この確認待ち操作はサーバーに存在しないか期限切れです。AI に再度依頼して新しい確認待ち操作を作成してください。"
                .to_string(),
        ),
        Ok(PendingTake::Forbidden) => Err("この確認待ち操作を実行する権限がありません。".to_string()),
        Err(error) => {
            tracing::warn!(%error, operation_id, "AI chat: reading an approval card failed");
            Err("pending operation store is unavailable".to_string())
        }
    }
}

/// 実行に失敗した操作を、取り出したときの会話に結び付けたまま戻す
/// (会話を消せば一緒に消える。chat-ui-feedback-2026-10-29.md U3b)。
pub fn restore_pending_operation(state: &ChatContext, taken: TakenOperation, uid: u32) {
    register_pending_operation(state, &taken.operation, uid, taken.session_id.as_deref());
}
