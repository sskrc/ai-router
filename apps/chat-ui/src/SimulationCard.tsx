import React, { useId, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Code2, Maximize2, Play, Square, X } from 'lucide-react';
import ScriptedPreviewFrame from '@rag-system/ui-kit/components/ScriptedPreviewFrame';
import type { SimulationRef } from './chatTypes';
import { useSimulationHtml } from './useSimulationHtml';
import { useChatHost } from './chatHost';
import { CodeBlock } from './CodeBlock';
import { useModalLayer } from '@rag-system/ui-kit/hooks/useModalLayer';
import { markRun, wasRun } from './simulationReviewed';
import styles from './SimulationCard.module.css';

interface SimulationCardProps {
    simulation: SimulationRef;
}

/**
 * A simulation the model wrote (`create_simulation`): its title, a button that
 * runs it, and its source.
 *
 * The page is the model's, written from whatever it had read, so nothing
 * runs until the button is pressed, and the first time it is shown, its code is
 * open above the button (`simulationReviewed.ts`): the reader runs what they
 * could read. It runs in `simulation-frame.html`: a sandbox with an opaque
 * origin (no session, no storage of the app's) under a policy that loads
 * nothing and opens no connection of its own kind, held by
 * `simulation-host.html`, whose policy keeps the frame from being sent to
 * another address. WebRTC is the one way out that policy does not close in
 * every browser (the policy file says), which is why the code is shown first.
 * The two pages are the package's (`assets/`) and the app serves them; where
 * it does is `ChatHost.simulationPage`, which has no default: without it the
 * card says the app cannot run simulations and still shows the source
 * (chat-features-2026-10-22.md M).
 */
const SimulationCard: React.FC<SimulationCardProps> = ({ simulation }) => {
    const { t } = useTranslation();
    const { simulationPage } = useChatHost();
    const [expanded, setExpanded] = useState(false);
    const titleId = useId();
    const layerRef = useModalLayer<HTMLDivElement>('all', { onEscape: () => setExpanded(false) });
    const [reviewed] = useState(() => wasRun(simulation.id));
    const [running, setRunning] = useState(false);
    // The code is open the first time: what is about to run is there to be read.
    const [showSource, setShowSource] = useState(() => !reviewed);
    const page = useSimulationHtml(simulation.id, running || showSource);
    return (
        <div className={styles.card}>
            <div className={styles.header}>
                <span className={styles.title}>{simulation.title}</span>
                <span className={styles.size}>{t('chat.simulation.size', { size: (simulation.size / 1024).toFixed(1) })}</span>
            </div>
            <p className={styles.note}>{simulationPage === undefined ? t('chat.simulation.unavailable') : reviewed ? t('chat.simulation.note') : t('chat.simulation.firstRun')}</p>
            <div className={styles.actions}>
                {simulationPage !== undefined && (
                    <button
                        type="button"
                        className={`ui-secondary-action ${styles.action}`}
                        aria-pressed={running}
                        onClick={() => {
                            if (!running) markRun(simulation.id);
                            setRunning((on) => !on);
                        }}
                    >
                        {running ? <Square size={13} /> : <Play size={13} />}
                        {running ? t('chat.simulation.stop') : t('chat.simulation.run')}
                    </button>
                )}
                <button
                    type="button"
                    className={`ui-secondary-action ${styles.action}`}
                    aria-expanded={showSource}
                    onClick={() => setShowSource((on) => !on)}
                >
                    <Code2 size={13} />
                    {showSource ? t('chat.simulation.hideSource') : t('chat.simulation.showSource')}
                </button>
                {running && (
                    <button type="button" className={`ui-secondary-action ${styles.action}`} onClick={() => setExpanded(true)}>
                        <Maximize2 size={13} />
                        {t('chat.simulation.expand')}
                    </button>
                )}
            </div>
            {page.status === 'error' && <p className={styles.error} role="status">{t('chat.simulation.unreadable')}</p>}
            {simulationPage !== undefined && running && page.status === 'ready' && !expanded && (
                <ScriptedPreviewFrame
                    src={simulationPage}
                    sandbox="allow-scripts"
                    html={page.html}
                    title={simulation.title}
                    className={styles.frame}
                />
            )}
            {showSource && page.status === 'ready' && <CodeBlock kind="source" spaced>{page.html}</CodeBlock>}
            {simulationPage !== undefined && running && expanded && page.status === 'ready' && createPortal(
                <div className={`modal-backdrop ${styles.overlay}`}>
                    <div ref={layerRef} role="dialog" aria-modal="true" aria-labelledby={titleId} className={styles.expanded}>
                        <div className={styles.expandedHeader}>
                            <h3 id={titleId} className={styles.expandedTitle}>{simulation.title}</h3>
                            <button type="button" className="ui-icon-button" onClick={() => setExpanded(false)} aria-label={t('chat.simulation.collapse')} title={t('chat.simulation.collapse')}>
                                <X size={20} />
                            </button>
                        </div>
                        <ScriptedPreviewFrame
                            src={simulationPage}
                            sandbox="allow-scripts"
                            html={page.html}
                            title={simulation.title}
                            className={styles.expandedFrame}
                        />
                    </div>
                </div>,
                document.body,
            )}
        </div>
    );
};

export default SimulationCard;
