import type { AiServiceName } from '@sskrc/ai-router-types/aiSettings'

export type CategoryId = 'llm' | 'media_gen' | 'audio' | 'vision_search'

export interface CategoryMeta {
  id: CategoryId
  labelJa: string
  labelEn: string
  descriptionJa: string
  descriptionEn: string
}

export const CATEGORIES: readonly CategoryMeta[] = [
  {
    id: 'llm',
    labelJa: 'チャット・推論 (LLM)',
    labelEn: 'Chat & Reasoning (LLM)',
    descriptionJa: 'ローカル Ollama や OpenAI / Anthropic 互換サーバー',
    descriptionEn: 'Local Ollama or OpenAI / Anthropic compatible servers',
  },
  {
    id: 'media_gen',
    labelJa: '画像・動画・3D 生成',
    labelEn: 'Image, Video & 3D',
    descriptionJa: '画像生成、動画生成 (HyperFlow)、3D メッシュ (TripoSR)',
    descriptionEn: 'Image, Video (HyperFlow), and 3D Mesh (TripoSR)',
  },
  {
    id: 'audio',
    labelJa: '音声・音楽',
    labelEn: 'Speech & Music',
    descriptionJa: '文字起こし (Whisper)、音声合成 (TTS)、音楽生成、音源分離',
    descriptionEn: 'Transcription (Whisper), TTS, Music generation, Separation',
  },
  {
    id: 'vision_search',
    labelJa: '認識・埋め込み',
    labelEn: 'Vision & Embeddings',
    descriptionJa: 'OCR、顔検出、画像類似度 (CLIP)、テキスト埋め込み',
    descriptionEn: 'OCR, Face detection, CLIP, Text embeddings',
  },
]

export interface ServiceMeta {
  service: AiServiceName
  category: CategoryId
  labelJa: string
  labelEn: string
  defaultUrl: string
  supportsDiscover?: boolean
}

export const SERVICE_CATALOG: readonly ServiceMeta[] = [
  { service: 'ollama', category: 'llm', labelJa: 'Ollama', labelEn: 'Ollama', defaultUrl: 'http://127.0.0.1:11434', supportsDiscover: true },
  { service: 'openai', category: 'llm', labelJa: 'OpenAI 互換', labelEn: 'OpenAI Compatible', defaultUrl: 'https://api.openai.com/v1', supportsDiscover: true },
  { service: 'anthropic', category: 'llm', labelJa: 'Anthropic', labelEn: 'Anthropic', defaultUrl: 'https://api.anthropic.com', supportsDiscover: true },
  { service: 'strata', category: 'llm', labelJa: 'Strata', labelEn: 'Strata', defaultUrl: 'http://127.0.0.1:8080', supportsDiscover: true },
  { service: 'image-gen', category: 'media_gen', labelJa: '画像生成', labelEn: 'Image Gen', defaultUrl: 'http://127.0.0.1:9000' },
  { service: 'hyperflow', category: 'media_gen', labelJa: '動画生成 (HyperFlow)', labelEn: 'Video Gen (HyperFlow)', defaultUrl: 'http://127.0.0.1:7861' },
  { service: 'triposr', category: 'media_gen', labelJa: '3D メッシュ (TripoSR)', labelEn: '3D Mesh (TripoSR)', defaultUrl: 'http://127.0.0.1:8000' },
  { service: 'whisper', category: 'audio', labelJa: '文字起こし (Whisper)', labelEn: 'Whisper', defaultUrl: 'http://127.0.0.1:8001' },
  { service: 'kokoro', category: 'audio', labelJa: '音声合成 (Kokoro)', labelEn: 'Kokoro TTS', defaultUrl: 'http://127.0.0.1:8003' },
  { service: 'tts-wrapper', category: 'audio', labelJa: '音声合成 (VOICEVOX 等)', labelEn: 'TTS Wrapper', defaultUrl: 'http://127.0.0.1:50021' },
  { service: 'music-gen', category: 'audio', labelJa: '音楽生成', labelEn: 'Music Gen', defaultUrl: 'http://127.0.0.1:9001' },
  { service: 'yue2-turbo', category: 'audio', labelJa: '音楽生成 (YuE2-Turbo)', labelEn: 'YuE2-Turbo', defaultUrl: 'http://127.0.0.1:7860' },
  { service: 'separator', category: 'audio', labelJa: '音源分離', labelEn: 'Separator', defaultUrl: 'http://127.0.0.1:8004' },
  { service: 'embedding', category: 'vision_search', labelJa: 'テキスト埋め込み', labelEn: 'Embedding', defaultUrl: 'http://127.0.0.1:8002' },
  { service: 'yomitoku', category: 'vision_search', labelJa: 'OCR (YomiToku)', labelEn: 'OCR (YomiToku)', defaultUrl: 'http://127.0.0.1:8005' },
  { service: 'face', category: 'vision_search', labelJa: '顔検出', labelEn: 'Face Detection', defaultUrl: 'http://127.0.0.1:8006' },
  { service: 'clip', category: 'vision_search', labelJa: '画像埋め込み (CLIP)', labelEn: 'CLIP', defaultUrl: 'http://127.0.0.1:8007' },
]

export const serviceMetaOf = (service: string): ServiceMeta =>
  SERVICE_CATALOG.find((item) => item.service === service) ?? {
    service: service as AiServiceName,
    category: 'vision_search',
    labelJa: service,
    labelEn: service,
    defaultUrl: 'http://127.0.0.1:8000',
  }

export const formatBytes = (bytes: number | null | undefined): string => {
  if (bytes == null || !Number.isFinite(bytes)) return '—'
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB', 'TB']
  let value = bytes / 1024
  let idx = 0
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024
    idx += 1
  }
  return `${value.toFixed(value >= 10 ? 1 : 2)} ${units[idx]}`
}
