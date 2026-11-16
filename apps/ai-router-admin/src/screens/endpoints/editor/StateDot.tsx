import React from 'react';
import styles from './StateDot.module.css';

export type Tone = 'good' | 'bad' | 'quiet';

const TONE: Record<Tone, string> = {
    good: styles.good,
    bad: styles.bad,
    quiet: styles.quiet,
};

/** A state with its dot: the server's, or one model's. */
export const State: React.FC<{ tone: Tone; title?: string; children: React.ReactNode }> = ({ tone, title, children }) => (
    <span className={`${styles.state} ${TONE[tone]}`} title={title}>
        <span className={styles.dot} aria-hidden="true" />
        {children}
    </span>
);
