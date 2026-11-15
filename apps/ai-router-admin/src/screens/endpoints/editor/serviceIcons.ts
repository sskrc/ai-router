import { createElement } from 'react';
import type { ReactElement } from 'react';
import { AudioLines, AudioWaveform, Binary, Box, Clapperboard, Cloud, ImagePlus, Images, Music, ScanFace, ScanText, Server, Volume2 } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import type { Family } from '@sskrc/ai-router-types/aiSettings';

/** The icon of a row, by what it does (a service the table does not know gets the server's). */
const FAMILY_ICON: Record<Family, LucideIcon> = {
    'llm': Server,
    'whisper': AudioLines,
    'ai-worker': Images,
    'tts': Volume2,
    'separation': AudioWaveform,
    'image-gen': ImagePlus,
    'music-gen': Music,
    'yue2-turbo': Music,
    'embedding': Binary,
    'tts-wrapper': Volume2,
    'triposr': Box,
    'hyperflow': Clapperboard,
};

/** The three ai-worker services do different things, so they get their own; hosted APIs get a cloud. */
const SERVICE_ICON: Record<string, LucideIcon> = {
    yomitoku: ScanText,
    face: ScanFace,
    clip: Images,
    openai: Cloud,
    anthropic: Cloud,
};

export const iconOf = (service: string, family: Family | undefined): LucideIcon =>
    SERVICE_ICON[service] ?? (family ? FAMILY_ICON[family] : Server);

/** The icon drawn at `size`: an element, so no component is chosen while a component renders. */
export const serviceIcon = (service: string, family: Family | undefined, size: number): ReactElement =>
    createElement(iconOf(service, family), { size });
