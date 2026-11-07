import React from 'react';
import { useTranslation } from 'react-i18next';

import type { ContextUsage } from './chatTypes';
import { contextUsageLevel, contextUsagePercent } from './chatMessages';
import styles from './ContextGauge.module.css';

/**
 * The composer's context gauge: a small ring that fills as the window does
 * (chat-context-gauge-2026-09-22.md).
 *
 * It reads the *latest* agent step, not the conversation: the backend only
 * carries the last 8 history entries forward, so what fills the window is
 * the tool results inside one turn. The ring therefore grows during a turn
 * and then stays put, rather than counting down over the session. A step
 * starts with a guess from what is sent (drawn faint), unless the server says
 * what it read before answering; the step's own count replaces it
 * (chat-ui-feedback-2026-10-29.md U2).
 *
 * Nothing is drawn when the backend published no window size (every hosted
 * API), because a ring needs an honest denominator and a guess from the
 * model name would be wrong for exactly the models people run locally.
 */

// off-scale: geometry of the ring inside a 20x20 viewBox, not a spacing step.
const RADIUS = 7;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

interface ContextGaugeProps {
    usage: ContextUsage | null;
}

const ContextGauge: React.FC<ContextGaugeProps> = ({ usage }) => {
    const { t } = useTranslation();
    const percent = contextUsagePercent(usage);
    if (usage === null || percent === null || usage.contextLength === null) return null;

    const level = contextUsageLevel(percent);
    const tone = level === 'danger' ? ` ${styles.danger}` : level === 'warn' ? ` ${styles.warn}` : '';
    const title = t(usage.estimated ? 'chat.context.tooltipEstimated' : 'chat.context.tooltip', {
        percent,
        used: usage.promptTokens.toLocaleString(),
        total: usage.contextLength.toLocaleString(),
    });

    return (
        <span
            className={`${styles.gauge}${tone}${usage.estimated ? ` ${styles.estimated}` : ''}`}
            role="img"
            aria-label={title}
            title={title}
        >
            <svg viewBox="0 0 20 20" aria-hidden="true" className={styles.ring}>
                <circle className={styles.track} cx="10" cy="10" r={RADIUS} />
                <circle
                    className={styles.fill}
                    cx="10"
                    cy="10"
                    r={RADIUS}
                    strokeDasharray={CIRCUMFERENCE}
                    strokeDashoffset={CIRCUMFERENCE * (1 - percent / 100)}
                    transform="rotate(-90 10 10)"
                />
            </svg>
            <span className={styles.value}>{percent}%</span>
        </span>
    );
};

export default ContextGauge;
