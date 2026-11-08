import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ChevronDown, Info, MessageSquarePlus, Sparkles } from 'lucide-react';
import DrawerMenuButton from '@sskrc/ui-kit/components/DrawerMenuButton';
import CapabilityGuide from './CapabilityGuide';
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
}

/** The chat's header: the conversation, the model, what the chat can do, and a new conversation. */
const ChatHeader: React.FC<ChatHeaderProps> = ({
    onMenuClick,
    sessionTitle,
    onOpenSessions,
    onNewConversation,
    compact,
    embedded,
}) => {
    const { t } = useTranslation();
    const [guideOpen, setGuideOpen] = useState(false);
    // The side panel's changes to the header's own classes.
    const on = (base: string, embeddedClass: string) => (embedded ? `${base} ${embeddedClass}` : base);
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
            {guideOpen && <CapabilityGuide />}
        </>
    );
};

export default ChatHeader;
