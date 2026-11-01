// Made from apps/backend-rs/src/ai_chat/tool_spec.rs by its test
// `the_frontend_types_are_generated_from_the_tools`. Not to be edited:
// run `RAG_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types` and commit it.

export type ToolClass = 'read' | 'edit_text' | 'change_files' | 'outbound' | 'web_search' | 'http_request' | 'code' | 'delegate' | 'bookkeeping' | 'ask';

export type ToolJob = 'yt_dlp' | 'conversion' | 'upscale' | 'generation' | 'separation';

/** What a tool is for, as a tool policy names it (`mcp:<server>` is an MCP server's). */
export type ToolProvider = 'builtin:files' | 'builtin:photos' | 'builtin:media' | 'builtin:web' | 'builtin:generate' | 'builtin:code' | 'builtin:agent';

export interface ChatToolInfo {
    class: ToolClass;
    provider: ToolProvider;
    job?: ToolJob;
}

/** The chat's built-in tools: what each does, who provides it, and the job its card starts. */
export const CHAT_TOOLS: Readonly<Record<string, ChatToolInfo>> = {
    search_rag: { class: 'read', provider: 'builtin:files' },
    search_files: { class: 'read', provider: 'builtin:files' },
    list_files: { class: 'read', provider: 'builtin:files' },
    list_chat_files: { class: 'read', provider: 'builtin:files' },
    read_file: { class: 'read', provider: 'builtin:files' },
    open_original_file: { class: 'read', provider: 'builtin:files' },
    inspect_file: { class: 'read', provider: 'builtin:files' },
    grep_files: { class: 'read', provider: 'builtin:files' },
    edit_file_replace: { class: 'edit_text', provider: 'builtin:files' },
    edit_file_lines: { class: 'edit_text', provider: 'builtin:files' },
    write_file: { class: 'edit_text', provider: 'builtin:files' },
    move_file: { class: 'change_files', provider: 'builtin:files' },
    delete_file: { class: 'change_files', provider: 'builtin:files' },
    create_directory: { class: 'change_files', provider: 'builtin:files' },
    photo_search: { class: 'read', provider: 'builtin:photos' },
    save_chat_files: { class: 'change_files', provider: 'builtin:files' },
    present_files: { class: 'bookkeeping', provider: 'builtin:files' },
    yt_dlp_search: { class: 'outbound', provider: 'builtin:web', job: 'yt_dlp' },
    yt_dlp_info: { class: 'outbound', provider: 'builtin:web', job: 'yt_dlp' },
    yt_dlp_download: { class: 'outbound', provider: 'builtin:web', job: 'yt_dlp' },
    yt_dlp_download_search: { class: 'outbound', provider: 'builtin:web', job: 'yt_dlp' },
    ffmpeg_convert: { class: 'outbound', provider: 'builtin:media', job: 'conversion' },
    image_upscale: { class: 'outbound', provider: 'builtin:media', job: 'upscale' },
    generate_image: { class: 'outbound', provider: 'builtin:generate', job: 'generation' },
    generate_music: { class: 'outbound', provider: 'builtin:generate', job: 'generation' },
    generate_music_turbo: { class: 'outbound', provider: 'builtin:generate', job: 'generation' },
    cover_music: { class: 'outbound', provider: 'builtin:generate', job: 'generation' },
    separate_audio: { class: 'outbound', provider: 'builtin:media', job: 'separation' },
    media_transcript: { class: 'read', provider: 'builtin:media' },
    video_frames: { class: 'read', provider: 'builtin:media' },
    run_code: { class: 'code', provider: 'builtin:code' },
    web_search: { class: 'web_search', provider: 'builtin:web' },
    todo_write: { class: 'bookkeeping', provider: 'builtin:agent' },
    ask_user: { class: 'ask', provider: 'builtin:agent' },
    task: { class: 'delegate', provider: 'builtin:agent' },
    tool_search: { class: 'bookkeeping', provider: 'builtin:agent' },
    http_request: { class: 'http_request', provider: 'builtin:web' },
    create_simulation: { class: 'bookkeeping', provider: 'builtin:generate' },
};
