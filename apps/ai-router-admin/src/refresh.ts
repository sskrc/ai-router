/**
 * How often the screens that watch the router ask it again: one beat for all of them. The router's own check of
 * each backend runs every 15 seconds (router/src/liveness.rs), so a faster beat only follows the GPU's side
 * (the models loaded, who is using them) closely.
 */
export const REFRESH_EVERY_MS = 5000
