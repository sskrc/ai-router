import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Sparkles, TriangleAlert } from 'lucide-react';
import OverlayScrollbar from '@sskrc/ui-kit/components/OverlayScrollbar';
import type { Capabilities } from '@sskrc/chat-types/capabilities';
import { capabilityGuide, type GuideSection } from './capabilityGuide';
import { useChatHost } from './chatHost';
import { useChatTransport } from './chatTransport';
import styles from './CapabilityGuide.module.css';

/** How long a read of what the server offers may take. */
const CAPABILITIES_TIMEOUT_MS = 3000;

/** `null`: it could not be read (the call failed, or the app's server has none). Undefined: not answered yet. */
type Read = Capabilities | null | undefined;

/**
 * What the chat can do, under the header: read from the server when the panel
 * opens (the panel exists only while it is open), so what it says is the
 * server's answer of that moment and nothing is polled for a panel nobody
 * opened. At most part of the page, scrolling inside: on a phone the sections
 * are taller than the screen, and the conversation under them was pushed off it
 * (chat-ui-feedback-2026-10-29.md U5).
 */
const CapabilityGuide: React.FC = () => {
    const { t, i18n } = useTranslation();
    const { tools } = useChatHost();
    const transport = useChatTransport();
    const [read, setRead] = useState<Read>(undefined);
    const ref = useRef<HTMLDivElement>(null);

    useEffect(() => {
        let mounted = true;
        const ask = async () => {
            try {
                const answer = await transport.fetchCapabilities({ timeoutMs: CAPABILITIES_TIMEOUT_MS });
                if (mounted) setRead(answer);
            } catch {
                // The server could not be reached, or the app's transport has no such call: the generic sentence.
                if (mounted) setRead(null);
            }
        };
        void ask();
        return () => {
            mounted = false;
        };
    }, [transport]);

    const sections = useMemo((): GuideSection[] => (
        read === undefined
            ? [{ id: 'loading', title: t('chat.capabilities.button'), body: t('chat.capabilities.loading') }]
            : capabilityGuide({ capabilities: read, tools, language: i18n.language, t })
    ), [read, tools, i18n.language, t]);

    return (
        <>
            <div ref={ref} className={`ui-oscroll ${styles.capabilityGuide}`}>
                {sections.map((section) => (
                    <div key={section.id} className={`${styles.guideSection}${section.notice ? ` ${styles.guideNotice}` : ''}`}>
                        {section.notice
                            ? <TriangleAlert size={14} className={styles.guideSectionIcon} />
                            : <Sparkles size={14} className={styles.guideSectionIcon} />}
                        <div className={styles.guideSectionText}>
                            <div className={styles.guideSectionTitle}>{section.title}</div>
                            {section.body && <div className={styles.guideSectionBody}>{section.body}</div>}
                            {section.items && (
                                <ul className={styles.guideSectionItems}>
                                    {section.items.map((item) => <li key={item}>{item}</li>)}
                                </ul>
                            )}
                        </div>
                    </div>
                ))}
            </div>
            <OverlayScrollbar targetRef={ref} />
        </>
    );
};

export default CapabilityGuide;
