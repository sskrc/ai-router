import React from 'react';
import styles from './ThinkingEffortSlider.module.css';

interface ThinkingEffortSliderProps {
    /** The steps, shallow to deep, by name. */
    labels: string[];
    /** The step in use; null when none is (the row's own is not a step). */
    index: number | null;
    label: string;
    disabled?: boolean;
    onChange: (index: number) => void;
}

/**
 * The thinking steps as one slider: a native range (the arrows, Home and End
 * move it, and it names its step to a screen reader) over a track with a dot
 * per step and the part up to the thumb filled. With no step in use the
 * thumb waits in the middle, faded, until it is moved.
 */
const ThinkingEffortSlider: React.FC<ThinkingEffortSliderProps> = ({ labels, index, label, disabled, onChange }) => {
    const last = labels.length - 1;
    const at = index ?? Math.floor(last / 2);
    // Where step k sits: the thumb's centre travels from half its width to the far end less that.
    const place = (k: number) => `calc(var(--thumb) / 2 + (100% - var(--thumb)) * ${last > 0 ? k / last : 0})`;
    return (
        <div className={`${styles.slider}${index === null ? ` ${styles.unset}` : ''}`}>
            <div className={styles.track} aria-hidden="true">
                {index !== null && <div className={styles.fill} style={{ width: `calc(${place(at)} + var(--thumb) / 2)` }} />}
                {labels.map((name, k) => (
                    <span key={name} className={`${styles.dot}${index !== null && k <= at ? ` ${styles.dotFilled}` : ''}`} style={{ left: place(k) }} />
                ))}
            </div>
            <input
                type="range"
                className={styles.input}
                min={0}
                max={last}
                step={1}
                value={at}
                disabled={disabled}
                aria-label={label}
                aria-valuetext={index === null ? undefined : labels[index]}
                onChange={(event) => onChange(Number(event.target.value))}
            />
        </div>
    );
};

export default ThinkingEffortSlider;
