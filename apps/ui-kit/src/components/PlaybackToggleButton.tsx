import React from 'react';
import { Play, Pause } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import styles from './PlaybackToggleButton.module.css';

interface PlaybackToggleButtonProps {
    isPlaying: boolean;
    onClick: () => void;
    size?: number;
    iconSize?: number;
    disabled?: boolean;
    className?: string;
}

const PlaybackToggleButton: React.FC<PlaybackToggleButtonProps> = ({
    isPlaying,
    onClick,
    size = 40,
    iconSize = 16,
    disabled = false,
    className,
}) => {
    const { t } = useTranslation();
    const label = isPlaying ? t('preview.pause') : t('preview.play');
    return (
        <button
            type="button"
            onClick={onClick}
            disabled={disabled}
            aria-label={label}
            title={label}
            className={className ? `ui-playback-toggle ${className}` : 'ui-playback-toggle'}
            style={{ width: size, height: size }}
        >
            {/* `fill="currentColor"` rather than a literal: `.ui-playback-toggle`
                already sets `color: var(--text-on-accent)`, and a hardcoded white
                would be the one thing in the button that could not follow it. */}
            {isPlaying
                ? <Pause size={iconSize} fill="currentColor" />
                : <Play size={iconSize} fill="currentColor" className={styles.playIcon} />}
        </button>
    );
};

export default PlaybackToggleButton;
