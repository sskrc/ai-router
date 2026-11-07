import React from 'react';
import styles from './ComposerFrame.module.css';

/**
 * The box a message is written in: the frame under the thread, the shell with
 * the focus ring, the bar of buttons, and the notice under it. The text
 * composer and the spoken conversation (VoiceCallView) are both set in it, so
 * the look is held once.
 */

/** The strip under the thread that holds the shell and the notice. */
export const ComposerFrame: React.FC<{ children: React.ReactNode }> = ({ children }) => (
    <div className={styles.composerFrame}>{children}</div>
);

/** The rounded box; `full` is the warning tone of full access. */
export const ComposerShell: React.FC<{ full?: boolean; children: React.ReactNode }> = ({ full, children }) => (
    <div className={`${styles.composerShell}${full ? ` ${styles.composerShellFull}` : ''}`}>{children}</div>
);

/** The row of buttons under the text. */
export const ComposerBar: React.FC<{ children: React.ReactNode }> = ({ children }) => (
    <div className={styles.composerBar}>{children}</div>
);

/** Pushes what follows it to the bar's right edge. */
export const ComposerSpacer: React.FC = () => <div className={styles.composerSpacer} />;

/** A line under the shell (a refusal, a hint). */
export const ComposerNotice: React.FC<{ children: React.ReactNode }> = ({ children }) => (
    <div className={styles.composerNotice} role="status">{children}</div>
);
