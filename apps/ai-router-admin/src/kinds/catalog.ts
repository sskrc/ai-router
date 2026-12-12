import type { ComponentType } from 'react'
import {
  AudioLines,
  AudioWaveform,
  Binary,
  Box,
  Clapperboard,
  Cuboid,
  Cloud,
  CircleHelp,
  Disc3,
  Eraser,
  Film,
  ImagePlus,
  Images,
  Layers,
  MessageSquareText,
  Mic,
  PhoneCall,
  MicVocal,
  Music,
  Music4,
  Palette,
  Plug,
  ScanEye,
  ScanFace,
  ScanText,
  Search,
  Server,
  Speech,
  Volume2,
} from 'lucide-react'
import type { AiServiceName } from '@sskrc/ai-router-types/aiSettings'

/**
 * What each kind of backend is for, in one place: the purpose it is filed under, its icon, and where it
 * usually runs. The status and the models screens both read this table, so a kind has one icon and one
 * place in the list everywhere. The words (name, one-line explanation) are in the locale files under
 * `admin.kinds.*`, found by the ids below.
 *
 * A kind is a row's `service` (the 16 of `deploy/ai-services.json`). The ones a token's policy lists
 * (`ServiceKind`) are another, shorter axis and are not here.
 */

/** Where a backend runs, in the words of `RowStatus.reach`: the router decides it from the row's address. */
export type Reach = 'this_machine' | 'other_node' | 'hosted_api'

export const REACHES: readonly Reach[] = ['this_machine', 'other_node', 'hosted_api']

/** An icon component: a lucide one, or an inline SVG of our own with the same props. */
export type KindIcon = ComponentType<{ size?: number | string; className?: string; 'aria-hidden'?: boolean | 'true' | 'false' }>

/** What a kind is used for. Each is a heading of the picker and a block of the models list. */
export const CATEGORY_IDS = ['text', 'search', 'vision', 'audio', 'image', 'music', 'video3d'] as const
export type CategoryId = (typeof CATEGORY_IDS)[number]

/** A row of a service this table does not know is filed here (an older or newer router than this screen). */
export const OTHER_CATEGORY = 'other'
export type CategoryKey = CategoryId | typeof OTHER_CATEGORY

export const CATEGORY_ICONS: Record<CategoryKey, KindIcon> = {
  text: MessageSquareText,
  search: Search,
  vision: ScanEye,
  audio: AudioLines,
  image: Palette,
  music: Music,
  video3d: Clapperboard,
  other: CircleHelp,
}

export interface KindInfo {
  service: AiServiceName
  category: CategoryId
  icon: KindIcon
  /** The usual places, the commonest first: the setup installs the first kind on this machine, the others are engines someone else hosts. */
  places: readonly Reach[]
}

/**
 * The table, in the order the picker lists them under their heading. The icons say what the kind does
 * and none repeats (the catalog test holds it): a chat server is a plug or a server or a cloud by where it runs,
 * the two readers of an image are a page of text and a face, and so on.
 */
export const KINDS: readonly KindInfo[] = [
  { service: 'ollama', category: 'text', icon: Server, places: ['this_machine', 'other_node'] },
  { service: 'openai', category: 'text', icon: Plug, places: ['hosted_api', 'this_machine', 'other_node'] },
  { service: 'anthropic', category: 'text', icon: Cloud, places: ['hosted_api'] },
  { service: 'strata', category: 'text', icon: Layers, places: ['other_node'] },
  { service: 'embedding', category: 'search', icon: Binary, places: ['this_machine', 'other_node'] },
  { service: 'clip', category: 'search', icon: Images, places: ['this_machine', 'other_node'] },
  { service: 'yomitoku', category: 'vision', icon: ScanText, places: ['this_machine', 'other_node'] },
  { service: 'face', category: 'vision', icon: ScanFace, places: ['this_machine', 'other_node'] },
  { service: 'whisper', category: 'audio', icon: Mic, places: ['this_machine', 'other_node'] },
  { service: 'kokoro', category: 'audio', icon: Volume2, places: ['this_machine', 'other_node'] },
  { service: 'tts-wrapper', category: 'audio', icon: Speech, places: ['other_node'] },
  { service: 'haru-server', category: 'audio', icon: PhoneCall, places: ['other_node'] },
  { service: 'separator', category: 'audio', icon: AudioWaveform, places: ['this_machine', 'other_node'] },
  { service: 'image-gen', category: 'image', icon: ImagePlus, places: ['other_node'] },
  { service: 'birefnet', category: 'image', icon: Eraser, places: ['this_machine', 'other_node'] },
  { service: 'music-gen', category: 'music', icon: Disc3, places: ['other_node'] },
  { service: 'ace-step', category: 'music', icon: Music4, places: ['other_node'] },
  { service: 'yue2-turbo', category: 'music', icon: MicVocal, places: ['other_node'] },
  { service: 'hyperflow', category: 'video3d', icon: Film, places: ['other_node'] },
  { service: 'triposr', category: 'video3d', icon: Box, places: ['other_node'] },
  { service: 'trellis2', category: 'video3d', icon: Cuboid, places: ['other_node'] },
]

export const kindInfo = (service: string): KindInfo | undefined => KINDS.find((kind) => kind.service === service)

/** The purpose a service is filed under; `other` for a service the table does not know. */
export const categoryOf = (service: string): CategoryKey => kindInfo(service)?.category ?? OTHER_CATEGORY

/** The icon of a kind, or the question mark of `other`. */
export const iconOfKind = (service: string): KindIcon => kindInfo(service)?.icon ?? CATEGORY_ICONS[OTHER_CATEGORY]

/** The kinds of each purpose, in the order of the headings, leaving out a purpose with none. */
export const kindsByCategory = (): { category: CategoryId; kinds: KindInfo[] }[] =>
  CATEGORY_IDS.map((category) => ({ category, kinds: KINDS.filter((kind) => kind.category === category) })).filter((group) => group.kinds.length > 0)

/** Where a backend runs: what the router found of its address, else the kind's usual place. */
export const placeOf = (service: string, reach: Reach | undefined): Reach => reach ?? kindInfo(service)?.places[0] ?? 'other_node'
