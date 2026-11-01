/**
 * A sound in the chat, played where it is: the explorer's music player
 * (`Viewers/Audio/AudioAnalysisPlayer.tsx`) in one card. Its round play
 * button sits on a square of the media ground that draws the spectrum, live
 * while the sound plays; beside it, the name over the time in figures and
 * the seek bar (chat-media-output-and-noise-2026-10-28.md).
 *
 * One plays at a time: a player that starts says so on the document, and
 * the one playing before pauses.
 */

import React, { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Volume2, VolumeX } from 'lucide-react';
import PlaybackToggleButton from '@rag-system/ui-kit/components/PlaybackToggleButton';
import { useOwnedAudioContext } from '@rag-system/ui-kit/hooks/useOwnedAudioContext';
import { formatDuration } from './chatAttachments';
import styles from './MiniAudioPlayer.module.css';

/** The event a player sends when it starts; the others pause. */
const STARTED = 'rag-mini-audio-started';

const BARS = 18;
const LOWEST_HZ = 40;
const HIGHEST_HZ = 16_000;
/** The bars at rest: a still spectrum, so the square never reads as empty. */
const RESTING = Array.from({ length: BARS }, (_, index) => 0.14 + 0.1 * Math.abs(Math.sin(index * 1.7)));

/**
 * The bars on the canvas, in the explorer spectrum's colours: the hue
 * follows a bar's place in the spectrum (drawing data, not chrome, so it
 * stays the same in both themes, as the ground under it does).
 */
const drawBars = (canvas: HTMLCanvasElement, levels: number[], alpha: number) => {
    const context = canvas.getContext('2d');
    if (!context) return;
    const ratio = window.devicePixelRatio || 1;
    const width = Math.max(1, Math.round(canvas.clientWidth * ratio));
    const height = Math.max(1, Math.round(canvas.clientHeight * ratio));
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    context.clearRect(0, 0, width, height);
    const gap = ratio;
    const bar = (width - gap * (levels.length - 1)) / levels.length;
    levels.forEach((level, index) => {
        const hue = (index / levels.length) * 300 + 200;
        context.fillStyle = `hsla(${hue}, 80%, 60%, ${alpha})`;
        const barHeight = Math.max(ratio * 2, level * height);
        context.fillRect(index * (bar + gap), height - barHeight, bar, barHeight);
    });
};

/** The analyser's bins, read at log-spaced frequencies as the explorer's bars are. */
const levelsOf = (analyser: AnalyserNode, bins: Uint8Array<ArrayBuffer>) => {
    analyser.getByteFrequencyData(bins);
    const binHz = analyser.context.sampleRate / analyser.fftSize;
    const span = HIGHEST_HZ / LOWEST_HZ;
    return Array.from({ length: BARS }, (_, index) => {
        const frequency = LOWEST_HZ * span ** (index / (BARS - 1));
        const bin = Math.min(bins.length - 1, Math.round(frequency / binHz));
        return bins[bin] / 255;
    });
};

interface MiniAudioPlayerProps {
    src: string;
    name: string;
    /** What goes after the time: the file's size. */
    meta?: string;
    /** `none` for a file not filed yet (a recording just sent). */
    preload?: 'none' | 'metadata';
    /** A control after the mute button (the chat's download). */
    extra?: React.ReactNode;
}

const MiniAudioPlayer: React.FC<MiniAudioPlayerProps> = ({ src, name, meta, preload = 'metadata', extra }) => {
    const { t } = useTranslation();
    const audioRef = useRef<HTMLAudioElement>(null);
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const analyserRef = useRef<AnalyserNode | null>(null);
    const owned = useOwnedAudioContext();
    const [playing, setPlaying] = useState(false);
    const [time, setTime] = useState(0);
    const [duration, setDuration] = useState(0);
    const [muted, setMuted] = useState(false);

    useEffect(() => {
        const audio = audioRef.current;
        if (!audio) return undefined;
        const onTime = () => setTime(audio.currentTime);
        const onDuration = () => setDuration(Number.isFinite(audio.duration) ? audio.duration : 0);
        const onPlay = () => {
            setPlaying(true);
            document.dispatchEvent(new CustomEvent(STARTED, { detail: audio }));
        };
        const onPause = () => setPlaying(false);
        const onOtherStarted = (event: Event) => {
            if ((event as CustomEvent<HTMLAudioElement>).detail !== audio) audio.pause();
        };
        audio.addEventListener('timeupdate', onTime);
        audio.addEventListener('loadedmetadata', onDuration);
        audio.addEventListener('durationchange', onDuration);
        audio.addEventListener('play', onPlay);
        audio.addEventListener('pause', onPause);
        audio.addEventListener('ended', onPause);
        document.addEventListener(STARTED, onOtherStarted);
        return () => {
            audio.removeEventListener('timeupdate', onTime);
            audio.removeEventListener('loadedmetadata', onDuration);
            audio.removeEventListener('durationchange', onDuration);
            audio.removeEventListener('play', onPlay);
            audio.removeEventListener('pause', onPause);
            audio.removeEventListener('ended', onPause);
            document.removeEventListener(STARTED, onOtherStarted);
        };
    }, []);

    // The spectrum: live while the sound plays, the resting bars otherwise.
    useEffect(() => {
        const canvas = canvasRef.current;
        const analyser = analyserRef.current;
        if (!canvas) return undefined;
        if (!playing || !analyser) {
            drawBars(canvas, RESTING, 0.45);
            return undefined;
        }
        const bins = new Uint8Array(analyser.frequencyBinCount);
        let frame = 0;
        const draw = () => {
            drawBars(canvas, levelsOf(analyser, bins), 0.85);
            frame = requestAnimationFrame(draw);
        };
        draw();
        return () => cancelAnimationFrame(frame);
    }, [playing]);

    /**
     * The sound goes through an analyser on its first play. The page's
     * files are on its own origin, so the analyser hears them; if the graph
     * cannot be made, the sound plays without the spectrum.
     */
    const listen = () => {
        const audio = audioRef.current;
        if (!audio || analyserRef.current) return;
        const context = owned.acquire();
        if (!context) return;
        try {
            const source = context.createMediaElementSource(audio);
            const analyser = context.createAnalyser();
            analyser.fftSize = 2048;
            analyser.smoothingTimeConstant = 0.8;
            source.connect(analyser);
            analyser.connect(context.destination);
            analyserRef.current = analyser;
        } catch {
            // Played without the spectrum.
        }
    };

    const toggle = () => {
        const audio = audioRef.current;
        if (!audio) return;
        if (!audio.paused) {
            audio.pause();
            return;
        }
        listen();
        void owned.current()?.resume();
        void audio.play().catch(() => setPlaying(false));
    };

    const toggleMute = () => {
        const audio = audioRef.current;
        if (!audio) return;
        audio.muted = !audio.muted;
        setMuted(audio.muted);
    };

    return (
        <div className={styles.player}>
            <audio ref={audioRef} src={src} preload={preload} />
            <div className={styles.stage}>
                <canvas ref={canvasRef} className={styles.spectrum} aria-hidden="true" />
                <PlaybackToggleButton isPlaying={playing} onClick={toggle} size={34} iconSize={14} className={styles.toggle} />
            </div>
            <div className={styles.body}>
                <div className={`ui-text-ellipsis ${styles.name}`} title={name}>{name}</div>
                <div className={styles.time}>
                    {formatDuration(time)} / {formatDuration(duration)}
                    {meta && ` · ${meta}`}
                </div>
                <div className={styles.controls}>
                    <input
                        type="range"
                        min="0"
                        max={duration || 0}
                        step="0.1"
                        value={Math.min(time, duration || 0)}
                        disabled={!duration}
                        onChange={(event) => {
                            const audio = audioRef.current;
                            if (audio) audio.currentTime = Number(event.target.value);
                        }}
                        aria-label={t('preview.audio.seekPosition')}
                        className={styles.seek}
                    />
                    <button
                        type="button"
                        onClick={toggleMute}
                        aria-label={muted ? t('preview.unmute') : t('preview.mute')}
                        title={muted ? t('preview.unmute') : t('preview.mute')}
                        className="ui-icon-button"
                    >
                        {muted ? <VolumeX size={15} /> : <Volume2 size={15} />}
                    </button>
                    {extra}
                </div>
            </div>
        </div>
    );
};

export default MiniAudioPlayer;
