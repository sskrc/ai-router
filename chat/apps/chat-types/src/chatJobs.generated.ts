// Made from chat/apps/backend-rs/host-contract/src/jobs.rs by its test
// `the_frontend_types_are_generated_from_the_chat_jobs`. Not to be edited: in
// chat/apps/backend-rs run `AI_CHAT_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts -- the_frontend_types` and commit it.

export type ChatJobKind = "conversion" | "upscale" | "separation" | "dubbing";

export type ChatJobState = "pending" | "running" | "completed" | "failed" | "cancelled";

export type ChatJob = { id: string, kind: ChatJobKind, state: ChatJobState, 
/**
 * Why it failed.
 */
error: string | null, 
/**
 * 0 to 100.
 */
progress: number, 
/**
 * What it is doing now, as its work says it ("queued", "upscaling").
 */
stage: string | null, 
/**
 * Unix seconds.
 */
created_at: number, 
/**
 * The source file's name; none for a job that reads no file (a
 * generation).
 */
source_name: string | null, 
/**
 * What it makes, in order: one file, or several (a separation's stems,
 * a generation's images).
 */
outputs: Array<ChatJobOutput>, 
/**
 * Whether what it makes goes into the app, or is a download only.
 */
save_to_app: boolean, 
/**
 * What the user is told of a job that completed all the same, as codes
 * (`truncated`: a piece cut at its engine's limit; `score_unreadable`:
 * a score the engine wrote that the dialect's reader refuses).
 */
warnings: Array<string>, };

export type ChatJobOutput = { 
/**
 * The file's name once the app has taken it in, the download's otherwise.
 */
name: string, 
/**
 * The app's id of the file it made, once taken in (what
 * `ChatTransport.fileUrl` reads, as `AppFile.id`).
 */
id: string | null, 
/**
 * The file is whole and may be fetched now, before the job ends: a job that
 * makes its outputs one after another says so as each is done. A kind that
 * makes them at the end leaves it false until the job completes.
 */
ready: boolean, };
