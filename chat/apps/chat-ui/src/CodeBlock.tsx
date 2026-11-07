import React from 'react';
import styles from './CodeBlock.module.css';

/** A block of code the model ran (`source`) or of text a call printed (`output`). */
export const CodeBlock: React.FC<{ kind: 'source' | 'output'; spaced?: boolean; children: React.ReactNode }> = ({ kind, spaced, children }) => (
    <pre className={`${styles.block} ${kind === 'source' ? styles.codeSource : styles.codeOutput}${spaced ? ` ${styles.spaced}` : ''}`}>{children}</pre>
);

/** The tint of a unified diff's line: added, removed, or a hunk's mark. */
const diffLineClass = (line: string): string | undefined => (
    line.startsWith('+') ? styles.diffAdd
        : line.startsWith('-') ? styles.diffDel
            : (line.startsWith('@@') || line.startsWith('...')) ? styles.diffHunk
                : undefined
);

/** A unified diff, one tinted line each; `hidden` counts the lines left out below. */
export const DiffBlock: React.FC<{ lines: readonly string[]; hidden: number }> = ({ lines, hidden }) => (
    <pre className={`${styles.block} ${styles.codeDiff}`}>
        {lines.map((line, index) => (
            <span key={index} className={diffLineClass(line)}>{line}{'\n'}</span>
        ))}
        {hidden > 0 && <span className={styles.diffHunk}>{`... (+${hidden})`}</span>}
    </pre>
);
