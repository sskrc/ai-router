// Made from apps/backend-rs/core/src/arbiter/mod.rs by its test
// `the_frontend_types_are_generated_from_the_snapshot`. Not to be edited:
// run `AI_ROUTER_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types` and commit it.

export type LeaseClass = "interactive" | "user_job" | "batch";

export type HolderSnapshot = { holder: string, class: LeaseClass, yielded: boolean, expires_in_seconds: number | null, };

export type ModelSnapshot = { service: string, model: string, 
/**
 * The uses that hold it now.
 */
users: number, resident: boolean, size: number | null, 
/**
 * Seconds since it was last used; `None` while it has users.
 */
idle_seconds: number | null, 
/**
 * A use of it is asked to let go for a model that waits.
 */
yield_requested: boolean, };

export type GpuGroupSnapshot = { group: string, holder: HolderSnapshot | null, shared: Array<string>, chat_claimed: boolean, waiting: number, 
/**
 * The models loaded on the group, and how many uses hold each.
 */
models: Array<ModelSnapshot>, 
/**
 * The requests that wait for the group's models.
 */
model_waiting: number, 
/**
 * What the models may take of the device (its memory less the margin),
 * when that is known.
 */
budget: number | null, };

export type MediaClassSnapshot = { class: string, running: number, queued: number, };

export type MediaJobSnapshot = { slots: number, running: number, queued: number, by_class: Array<MediaClassSnapshot>, };

export type ArbiterSnapshot = { gpu: Array<GpuGroupSnapshot>, media: MediaJobSnapshot, };
