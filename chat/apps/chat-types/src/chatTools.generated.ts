// Made from chat/apps/backend-rs/server/src/turns/media.rs and chat/apps/backend-rs/harness/src/tool_spec.rs by the test
// `the_frontend_table_of_the_chat_tools_is_generated`. Not to be edited: in
// chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-chat-server --lib -- the_frontend_table_of_the_chat_tools` and commit it.

export type ToolClass = 'read' | 'edit_text' | 'change_files' | 'outbound' | 'web_search' | 'http_request' | 'code' | 'delegate' | 'bookkeeping' | 'ask';

export type ToolJob = 'yt_dlp' | 'conversion' | 'upscale' | 'generation' | 'separation';

/** What a tool is for, as a tool policy names it (`mcp:<server>` is an MCP server's). */
export type ToolProvider = 'builtin:media' | 'builtin:web' | 'builtin:generate' | 'builtin:code' | 'builtin:agent';

export interface ChatToolInfo {
    class: ToolClass;
    provider: ToolProvider;
    job?: ToolJob;
}

/** The chat's tools: what each does, who provides it, and the job its card starts. The tools of the app that calls the turn are the app's (`ChatHost.tools`). */
export const CHAT_TOOLS: Readonly<Record<string, ChatToolInfo>> = {
    media_transcript: { class: 'read', provider: 'builtin:media' },
    view_image: { class: 'read', provider: 'builtin:media' },
    video_frames: { class: 'read', provider: 'builtin:media' },
    ffmpeg_convert: { class: 'bookkeeping', provider: 'builtin:media', job: 'conversion' },
    image_upscale: { class: 'bookkeeping', provider: 'builtin:media', job: 'upscale' },
    separate_audio: { class: 'bookkeeping', provider: 'builtin:media', job: 'separation' },
    generate_image: { class: 'bookkeeping', provider: 'builtin:generate', job: 'generation' },
    generate_music: { class: 'bookkeeping', provider: 'builtin:generate', job: 'generation' },
    generate_music_turbo: { class: 'bookkeeping', provider: 'builtin:generate', job: 'generation' },
    cover_music: { class: 'bookkeeping', provider: 'builtin:generate', job: 'generation' },
    yt_dlp_info: { class: 'outbound', provider: 'builtin:web', job: 'yt_dlp' },
    yt_dlp_search: { class: 'outbound', provider: 'builtin:web', job: 'yt_dlp' },
    yt_dlp_download: { class: 'outbound', provider: 'builtin:web', job: 'yt_dlp' },
    yt_dlp_download_search: { class: 'outbound', provider: 'builtin:web', job: 'yt_dlp' },
    run_code: { class: 'code', provider: 'builtin:code' },
    web_search: { class: 'web_search', provider: 'builtin:web' },
    todo_write: { class: 'bookkeeping', provider: 'builtin:agent' },
    ask_user: { class: 'ask', provider: 'builtin:agent' },
    task: { class: 'delegate', provider: 'builtin:agent' },
    tool_search: { class: 'bookkeeping', provider: 'builtin:agent' },
    http_request: { class: 'http_request', provider: 'builtin:web' },
    create_simulation: { class: 'bookkeeping', provider: 'builtin:generate' },
};
