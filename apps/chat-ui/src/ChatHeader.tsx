import React, { useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronDown, Info, MessageSquarePlus, Sparkles } from 'lucide-react';
import DrawerMenuButton from '@rag-system/ui-kit/components/DrawerMenuButton';
import OverlayScrollbar from '@rag-system/ui-kit/components/OverlayScrollbar';
import styles from './ChatHeader.module.css';

interface ChatHeaderProps {
    onMenuClick?: () => void;
    /** The open conversation's title (below COMPACT it replaces the page name). */
    sessionTitle: string;
    onOpenSessions: () => void;
    onNewConversation: () => void;
    /** Below COMPACT the new-conversation button drops its label. */
    compact: boolean;
    /** The editor's side panel: the compact header at any window width, with room for the panel's own close button. */
    embedded?: boolean;
    /** Which parts of the capability guide apply: the tools the chat is given now (`/ai/status` `tools`), and whether a model can be chosen. */
    guide: { tools: readonly string[]; modelChoice: boolean };
}

type GuideSection = 'rag' | 'webSearch' | 'files' | 'video' | 'conversion' | 'upscale'
    | 'imageGeneration' | 'musicGeneration' | 'separation' | 'attachments' | 'subagents';

/**
 * The guide's sections in order, each with the tools it tells of: shown only
 * while the chat is given one of them, so an engine that is not set up or does
 * not answer is told of nowhere (ai-feature-availability-2026-10-27.md). Music
 * has two tools, each offered by its own engine (yue2-music-backends-2026-10-29.md).
 */
const GUIDE: ReadonlyArray<{ section: GuideSection; tools?: readonly string[] }> = [
    { section: 'rag' },
    { section: 'webSearch', tools: ['web_search'] },
    { section: 'files' },
    { section: 'video', tools: ['yt_dlp_search'] },
    { section: 'conversion', tools: ['ffmpeg_convert'] },
    { section: 'upscale', tools: ['image_upscale'] },
    { section: 'imageGeneration', tools: ['generate_image'] },
    { section: 'musicGeneration', tools: ['generate_music', 'generate_music_turbo', 'cover_music'] },
    { section: 'separation', tools: ['separate_audio'] },
    { section: 'attachments' },
    { section: 'subagents' },
];

/** The chat's header: the conversation, the model, what the chat can do, and a new conversation. */
const ChatHeader: React.FC<ChatHeaderProps> = ({
    onMenuClick,
    sessionTitle,
    onOpenSessions,
    onNewConversation,
    compact,
    embedded,
    guide,
}) => {
    const { t } = useTranslation();
    const [guideOpen, setGuideOpen] = useState(false);
    const guideRef = useRef<HTMLDivElement>(null);
    // The side panel's changes to the header's own classes.
    const on = (base: string, embeddedClass: string) => (embedded ? `${base} ${embeddedClass}` : base);
    const visibleSections = guideOpen
        ? GUIDE.filter(({ section, tools }) => (tools ? tools.some((tool) => guide.tools.includes(tool)) : section !== 'subagents' || guide.modelChoice))
            .map(({ section }) => ({
                title: t(`chat.capabilities.sections.${section}.title`),
                body: t(`chat.capabilities.sections.${section}.body`),
            }))
        : [];

    return (
        <>
            <header className={on(styles.chatHeader, styles.headerEmbedded)}>
                {onMenuClick && <DrawerMenuButton onClick={onMenuClick} />}
                <div className={on(styles.heading, styles.headingEmbedded)}>
                    {/* Below COMPACT this replaces the page name: the title of
                        the conversation you are in, and the way back to the
                        list. It replaced a second `ui-drawer-button` that sat
                        next to the nav drawer's and looked identical to it. */}
                    <button
                        type="button"
                        className={on(styles.headerSession, styles.headerSessionEmbedded)}
                        onClick={onOpenSessions}
                        aria-label={t('chat.sessions.open')}
                    >
                        <span className="ui-text-ellipsis">{sessionTitle}</span>
                        <ChevronDown size={14} className={styles.sessionChevron} />
                    </button>
                    <h2 className={on(styles.title, styles.titleEmbedded)}>
                        <Sparkles size={20} className={`gradient-text ${styles.titleIcon}`} />
                        <span className={`ui-text-ellipsis ${styles.name}`}>{t('chat.title')}</span>
                    </h2>
                </div>
                <div className={styles.headerActions}>
                    <button
                        type="button"
                        onClick={() => setGuideOpen((value) => !value)}
                        aria-expanded={guideOpen}
                        aria-label={t('chat.capabilities.button')}
                        title={t('chat.capabilities.button')}
                        className={`${styles.guideButton} ${guideOpen ? styles.guideButtonOpen : styles.guideButtonClosed}`}
                    >
                        <Info size={14} />
                        <span className={on(styles.guideLabel, styles.guideLabelEmbedded)}>{t('chat.capabilities.button')}</span>
                    </button>
                    <button
                        type="button"
                        onClick={onNewConversation}
                        aria-label={t('chat.sessions.new')}
                        title={t('chat.sessions.new')}
                        className={styles.newConversationButton}
                    >
                        <MessageSquarePlus size={14} />
                        {!compact && <span>{t('chat.sessions.new')}</span>}
                    </button>
                </div>
            </header>
            {/* At most part of the page, scrolling inside: on a phone the
                sections are taller than the screen, and the conversation
                under them was pushed off it (chat-ui-feedback-2026-10-29.md U5). */}
            {visibleSections.length > 0 && (
                <div ref={guideRef} className={`ui-oscroll ${styles.capabilityGuide}`}>
                    {visibleSections.map((section) => (
                        <div key={section.title} className={styles.guideSection}>
                            <Sparkles size={14} className={styles.guideSectionIcon} />
                            <div className={styles.guideSectionText}>
                                <div className={styles.guideSectionTitle}>{section.title}</div>
                                <div className={styles.guideSectionBody}>{section.body}</div>
                            </div>
                        </div>
                    ))}
                </div>
            )}
            {visibleSections.length > 0 && <OverlayScrollbar targetRef={guideRef} />}
        </>
    );
};

export default ChatHeader;
