// Made from chat/apps/backend-rs/host-contract/src/contract.rs by its test
// `the_frontend_types_are_generated_from_the_card`. Not to be edited:
// in chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts -- the_frontend_types` and commit it.

export type CardFormat = "diff" | "markdown" | "json" | "text";

export type CardPreview = { format: CardFormat, body: string, };

export type ApprovalCard = { title: string, summary: string, preview?: CardPreview, 
/**
 * What "always allow" is remembered by. Left out, it is the tool.
 */
approval_key?: string, 
/**
 * The app's own kind of card.
 */
kind?: string, 
/**
 * What the app's own kind of card is drawn from: the screen reads
 * these when it has registered a way to draw `kind`, and draws the
 * fields above when it has not.
 */
fields?: unknown, };

export type HostApproval = "none" | "always" | "after_read";

export type HostToolSpec = { 
/**
 * What the model calls it. Not a name of a built-in tool.
 */
name: string, description: string, 
/**
 * JSON Schema of the arguments (an object).
 */
input_schema: unknown, approval: HostApproval, 
/**
 * A call brings in what the user can see: it counts as a read for
 * `after_read` and for the web search's card, and on a row that
 * confirms reads it is a card.
 */
reads: boolean, 
/**
 * The app makes the card's content (`Preview`). Otherwise the turn makes
 * a card of the arguments and calls `Execute` alone.
 */
preview: boolean, 
/**
 * Named in one line, its definition loaded when the model asks
 * (`tool_search`): for the tools a turn seldom needs.
 */
defer: boolean, 
/**
 * The name the screen shows for a call.
 */
display?: string, 
/**
 * The arguments that name what a call changes (the first one the call
 * has): a call that failed is work left undone until the same is done on
 * the same place, and the turn is not let end on it without a word
 * (`FileOperationLedger`). Empty: the tool is not tracked.
 */
target_args?: Array<string>, 
/**
 * Tools of one family stand for each other: a failed call is settled by
 * the success of any tool of its family on the same place (an edit for a
 * failed write). Left out, a tool is its own family.
 */
family?: string, 
/**
 * The model writes a file's text into a call's arguments, at length:
 * while they stream in, the screen is shown the call as it is written
 * (`tool_draft`: the file, as the argument `target`, `path` or `file`
 * names it, and how many lines so far; never the text), and an API that
 * holds a call's arguments back until they are whole (Anthropic's) is
 * asked to stream them. Which tools write a file is the app's to say: the
 * chat names none of an app's tools (chat-product-split-l2b-2026-11-08.md).
 */
drafts?: boolean, };

export type HostPhase = "preview" | "execute";

export type HostToolCall = { 
/**
 * The model's call. Its `Preview` and its `Execute` carry the same one.
 */
call_id: string, name: string, arguments: unknown, phase: HostPhase, 
/**
 * What `Preview` answered, given back to `Execute` of an approved card.
 */
operation_ref?: string, };

export type HostToolOutcome = { "status": "preview", card: ApprovalCard, operation_ref?: string, } | { "status": "done", content: string, summary?: string, 
/**
 * What the answer rests on, as the screen lists them
 * (files, hits): the answer's sources, if the tool says so.
 */
sources?: Array<unknown>, 
/**
 * Pictures the model is shown with the result (base64).
 */
images: Array<string>, 
/**
 * The result's other fields, an object: they go to the screen's
 * event as they are (`source_count`, `file_count`,
 * `unit_count`, `raw`, `presented_files`). To an approved card's
 * `Execute`, what the app says of what it did.
 */
data?: unknown, 
/**
 * Files the tool hands the conversation: ids of the chat's files
 * (`chat:<id>`, or the bare id) the app kept for the turn's holder
 * (`POST /v1/files` under the turn's token and end user) after it checked
 * the user may have them. The model is told them and can give them to
 * its tools (`run_code`, the media tools), and the screen shows them.
 * One that is not the turn's holder's is not handed (the model is told
 * how many were not).
 */
files?: Array<string>, } | { "status": "failed", message: string, retryable: boolean, 
/**
 * `message` without what it quotes of the user's files, for a
 * row whose reads wait for a click (what an edit that did not
 * match shows of the file is the user's, not the model's).
 */
message_without_content?: string, };
