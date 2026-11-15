// Made from apps/backend-rs/core/src/settings.rs by its test
// `the_frontend_types_are_generated_from_the_settings`. Not to be edited:
// run `AI_ROUTER_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types` and commit it.

export type ThinkingSupport = "toggle" | "always" | "none";

export type ThinkingLevel = "minimal" | "low" | "medium" | "high" | "xhigh" | "max";

export type ThinkingWire = "reasoning_effort" | "chat_template_kwargs" | "disabled" | "between_tools";

export type AiEndpoint = { service: string, url: string, group: string, 
/**
 * The key the server at `url` asks for, on a row of any service:
 * Anthropic's `x-api-key` on an `anthropic` row, `Authorization: Bearer`
 * on every other (a cloud API, a llama-server started with `--api-key`,
 * an AI node's gateway). None: the calls carry no key. It goes to this
 * row's URL only ([`Self::api_key_to_send`], ai-backend-api-keys-2026-10-28.md).
 */
api_key?: string, 
/**
 * LLM rows: the one model this row serves (Ollama model name, or the
 * id an OpenAI-compatible server lists at `GET /models`).
 */
model?: string, 
/**
 * Stable identifier: what the assignments, the chat switcher and the
 * browser's saved choice name. The UI generates one on add; rows without
 * one (TOML) get a deterministic id from service, url and model
 * (`derive_row_id`). Every row has one once read.
 */
id?: string, 
/**
 * LLM rows: display name. Empty = `model @ group` (the group names the
 * backend the row runs on: gpu1, remote1, cloud, ...).
 */
label?: string, 
/**
 * LLM rows: sampling temperature as text. Absent = the default
 * (`DEFAULT_LLM_TEMPERATURE`); empty string = do not send the field
 * (reasoning models that reject it).
 */
temperature?: string, 
/**
 * LLM rows: the context window in tokens. An Ollama is asked for this
 * window (`num_ctx`); absent, for the model's own inside
 * `AI_OLLAMA_NUM_CTX_MIN`..`MAX`. A hosted API has nowhere to ask for it,
 * so this is the window its gauge counts against (llama-server's
 * `/props` still wins when it answers); absent, the chat hides its ring
 * rather than guess a share of an unknown window.
 */
context_length?: number, 
/**
 * LLM rows: whether the model takes images, for a server that cannot be
 * asked (a hosted API). Absent = what the server says; a server that
 * says nothing takes images on a row checked for captions only
 * (`LlmModel::wire`, `LlmClient::image_capability`).
 */
images?: boolean, 
/**
 * LLM rows: whether what the chat's read tools return waits for the
 * user's click before it goes to this row's model
 * (security-review-fixes-2026-10-06.md SR-25). Absent = on for a row on
 * another node (`RowReach::OtherNode`), off otherwise.
 */
confirm_reads?: boolean, 
/**
 * LLM rows: how the model thinks (chat-features-2026-10-22.md T).
 * Absent (`auto`) = what its server says.
 */
thinking?: ThinkingSupport, 
/**
 * LLM rows: how deeply a thinking model thinks when the user has not
 * chosen. Absent = the server's default.
 */
thinking_level?: ThinkingLevel, 
/**
 * LLM rows: the depths the admin lets the user choose from
 * (chat-features-2026-10-22.md T, 10-24). Absent or empty = the user
 * does not choose and `thinking_level` is used. Kept shallow to deep
 * without repeats (`thinking::offered_levels`), and only the family's
 * (`LlmProvider::thinking_levels`).
 */
thinking_levels?: Array<ThinkingLevel>, 
/**
 * LLM rows of a family with more than one way to say it
 * (`LlmProvider::thinking_wires`); one of another family is dropped.
 * Absent = what the server shows, else the family's first.
 */
thinking_wire?: ThinkingWire, 
/**
 * LLM rows: how many calls the row takes at once (chat-features-2026-10-22.md
 * L). Absent = 1 for every family and group: the admin raises it for a
 * server known to take more.
 */
max_parallel?: number, 
/**
 * Whether the dashboard measures the row. Absent =
 * `ai_backends::benchmark_by_default` (off on a hosted API, which bills
 * each call).
 */
benchmark?: boolean, 
/**
 * `image-gen` rows: the most images one request may ask for. Absent =
 * [`DEFAULT_MAX_IMAGES`]. The admin's: the machine behind the row is
 * theirs to know.
 */
max_images?: number, 
/**
 * `image-gen` rows: the longest side, in pixels, of an image a request
 * may ask for and an engine may send back. Absent =
 * [`DEFAULT_MAX_IMAGE_SIDE`].
 */
max_image_side?: number, 
/**
 * `music-gen` and `hyperflow` rows: the longest piece or clip, in seconds,
 * a request may ask for. Absent = [`DEFAULT_MAX_MUSIC_SECONDS`] for music,
 * [`DEFAULT_MAX_VIDEO_SECONDS`] for video.
 */
max_duration?: number, 
/**
 * `image-gen` and `music-gen` rows: which engine, version and licence
 * the row's server runs, in the admin's words (FLUX.2 [klein] 4B,
 * Apache-2.0). Shown beside the row and to the admin who assigns it;
 * the licences of these engines differ in what may be done with their
 * output, and the backend cannot ask the server.
 */
license_note?: string, 
/**
 * `separation` rows: the models of the engine a user may ask for, by
 * their ids (`GET /api/ai/models`). Absent = the engine's first-listed
 * (its default) only. The admin's: the models differ much in what they
 * take of the GPU and the time, and the engine lists what it has, not
 * what it is meant to be asked for.
 */
allowed_models?: Array<string>, 
/**
 * `openai` rows: the server is llama.cpp's `llama-server` in router mode
 * (started without a model: `POST /models/unload` and `GET /models`
 * exist), so the router can ask it to let a model go. Absent = false, as
 * today: nothing is sent, since a row of the family may as well be a
 * cloud API, which must never be sent an unload. The admin's word, not a
 * guess from the server (new-backends-2026-11-15.md section 1 (a)).
 */
router_mode?: boolean, };

export type AiAssignments = { 
/**
 * The chat's model unless the user switches: one row, the model the
 * chat opens on (ai-chat-default-single-2026-10-26.md).
 */
chat?: string, 
/**
 * The rows the index captions with (the batch picks one whose group is
 * free). Empty: no captions.
 */
caption?: Array<string>, 
/**
 * Empty reads as unset: the chat's row.
 */
subtitle_translation?: Array<string>, };

export type ModelBundle = { 
/**
 * What names the bundle where a row's id goes. Not the id of any row,
 * nor of another bundle ([`check_model_bundles`]).
 */
id: string, 
/**
 * The name the model menu shows. Absent = the id.
 */
label?: string, 
/**
 * The ids of the rows of the endpoint table that serve it, in the order
 * they are tried: each an LLM row with a model.
 */
members: Array<string>, };

export type Family = "llm" | "ai-worker" | "whisper" | "tts" | "separation" | "image-gen" | "music-gen" | "yue2-turbo" | "embedding" | "tts-wrapper" | "triposr" | "hyperflow";

export type RowField = "model" | "label" | "temperature" | "context_length" | "images" | "confirm_reads" | "thinking" | "thinking_level" | "thinking_levels" | "thinking_wire" | "max_parallel" | "benchmark" | "max_images" | "max_image_side" | "max_duration" | "license_note" | "allowed_models" | "router_mode";

export type Purpose = "chat" | "caption" | "subtitle_translation";

export type ServiceTraits = { service: string, family: Family, 
/**
 * The fields a row of it takes; the others are dropped when a row is
 * read.
 */
fields: Array<RowField>, 
/**
 * The backend pulls a model the server does not have (Ollama).
 */
can_pull: boolean, 
/**
 * Switching its GPU group lets go of its model (`/api/ai/unload`, or
 * Ollama's `keep_alive: 0`). A line of the family: whether a row of it
 * does is [`Self::unloads`], which an `openai` row's `router_mode` will
 * change (new-backends-2026-11-15.md L1).
 */
can_unload: boolean, 
/**
 * Measured unless the admin turns it off (a row on a hosted API is not,
 * whatever this says: it would be billed).
 */
benchmark_by_default: boolean, 
/**
 * What its rows can be assigned to.
 */
purposes: Array<Purpose>, 
/**
 * The group of a row whose admin left it blank.
 */
default_group: string, 
/**
 * The ways a row may say whether its model thinks, the default first;
 * empty for a family with one way.
 */
thinking_wires: Array<ThinkingWire>, 
/**
 * The depths its API takes, shallow to deep (`LlmProvider::thinking_levels`);
 * empty for a service that does not think.
 */
thinking_levels: Array<ThinkingLevel>, 
/**
 * What a new row's URL looks like (empty for an engine hosted
 * elsewhere, which has no port of the list).
 */
url_example: string, model_example?: string, };

/** The services an endpoint row may name (`deploy/ai-services.json`). */
export const AI_ENDPOINT_SERVICES = ['ollama', 'openai', 'anthropic', 'whisper', 'yomitoku', 'face', 'clip', 'kokoro', 'separator', 'image-gen', 'music-gen', 'yue2-turbo', 'tts-wrapper', 'triposr', 'hyperflow', 'embedding'] as const;

export type AiServiceName = (typeof AI_ENDPOINT_SERVICES)[number];

/** What a row of each service takes, and what the backend does with it (`common::ai_backends::traits`). */
export const AI_SERVICE_TRAITS: ServiceTraits[] = [
  {
    "service": "ollama",
    "family": "llm",
    "fields": [
      "model",
      "label",
      "temperature",
      "context_length",
      "confirm_reads",
      "thinking",
      "thinking_level",
      "thinking_levels",
      "max_parallel",
      "benchmark"
    ],
    "can_pull": true,
    "can_unload": true,
    "benchmark_by_default": true,
    "purposes": [
      "chat",
      "caption",
      "subtitle_translation"
    ],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [
      "low",
      "medium",
      "high"
    ],
    "url_example": "http://127.0.0.1:11434",
    "model_example": "gemma4:e4b"
  },
  {
    "service": "openai",
    "family": "llm",
    "fields": [
      "model",
      "label",
      "temperature",
      "context_length",
      "images",
      "confirm_reads",
      "thinking",
      "thinking_level",
      "thinking_levels",
      "thinking_wire",
      "router_mode",
      "max_parallel",
      "benchmark"
    ],
    "can_pull": false,
    "can_unload": false,
    "benchmark_by_default": true,
    "purposes": [
      "chat",
      "caption",
      "subtitle_translation"
    ],
    "default_group": "cloud",
    "thinking_wires": [
      "reasoning_effort",
      "chat_template_kwargs"
    ],
    "thinking_levels": [
      "minimal",
      "low",
      "medium",
      "high",
      "xhigh"
    ],
    "url_example": "http://127.0.0.1:8080/v1",
    "model_example": "gpt-5-mini / qwen3-vl-2b"
  },
  {
    "service": "anthropic",
    "family": "llm",
    "fields": [
      "model",
      "label",
      "context_length",
      "images",
      "confirm_reads",
      "thinking",
      "thinking_level",
      "thinking_levels",
      "thinking_wire",
      "max_parallel",
      "benchmark"
    ],
    "can_pull": false,
    "can_unload": false,
    "benchmark_by_default": true,
    "purposes": [
      "chat",
      "caption",
      "subtitle_translation"
    ],
    "default_group": "cloud",
    "thinking_wires": [
      "disabled",
      "between_tools"
    ],
    "thinking_levels": [
      "low",
      "medium",
      "high",
      "xhigh",
      "max"
    ],
    "url_example": "https://api.anthropic.com",
    "model_example": "claude-sonnet-4-6"
  },
  {
    "service": "whisper",
    "family": "whisper",
    "fields": [
      "benchmark"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": true,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": "http://127.0.0.1:8604"
  },
  {
    "service": "yomitoku",
    "family": "ai-worker",
    "fields": [
      "benchmark"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": true,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": "http://127.0.0.1:8601"
  },
  {
    "service": "face",
    "family": "ai-worker",
    "fields": [
      "benchmark"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": true,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": "http://127.0.0.1:8602"
  },
  {
    "service": "clip",
    "family": "ai-worker",
    "fields": [
      "benchmark"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": true,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": "http://127.0.0.1:8603"
  },
  {
    "service": "kokoro",
    "family": "tts",
    "fields": [
      "benchmark"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": true,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": "http://127.0.0.1:8605"
  },
  {
    "service": "separator",
    "family": "separation",
    "fields": [
      "benchmark",
      "allowed_models"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": true,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": "http://127.0.0.1:8606"
  },
  {
    "service": "image-gen",
    "family": "image-gen",
    "fields": [
      "benchmark",
      "max_images",
      "max_image_side",
      "license_note"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": false,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": ""
  },
  {
    "service": "music-gen",
    "family": "music-gen",
    "fields": [
      "benchmark",
      "max_duration",
      "license_note"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": false,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": ""
  },
  {
    "service": "yue2-turbo",
    "family": "yue2-turbo",
    "fields": [
      "benchmark",
      "license_note"
    ],
    "can_pull": false,
    "can_unload": false,
    "benchmark_by_default": false,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": ""
  },
  {
    "service": "tts-wrapper",
    "family": "tts-wrapper",
    "fields": [
      "benchmark",
      "license_note"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": false,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": ""
  },
  {
    "service": "triposr",
    "family": "triposr",
    "fields": [
      "license_note"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": false,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": ""
  },
  {
    "service": "hyperflow",
    "family": "hyperflow",
    "fields": [
      "license_note",
      "max_duration"
    ],
    "can_pull": false,
    "can_unload": true,
    "benchmark_by_default": false,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": ""
  },
  {
    "service": "embedding",
    "family": "embedding",
    "fields": [
      "model",
      "max_parallel"
    ],
    "can_pull": false,
    "can_unload": false,
    "benchmark_by_default": false,
    "purposes": [],
    "default_group": "gpu1",
    "thinking_wires": [],
    "thinking_levels": [],
    "url_example": "http://127.0.0.1:6900"
  }
];
