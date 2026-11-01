import React, { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ExternalLink, Maximize2, X, ZoomIn, ZoomOut } from 'lucide-react';
import { useStagePanZoom } from '../hooks/useStagePanZoom';
import { useModalLayer } from '../hooks/useModalLayer';

// A diagram or a picture laid over the whole screen, to be pinched, dragged
// and zoomed: what a Mermaid chart or a plot in the AI chat is shrunk to fit
// a phone's column cannot be read in place (mobile-viewer-ui-2026-10-05.md).
//
// Portalled to <body> in the band above the file viewer, because the chat
// also runs inside the preview overlay.

export type LightboxMedia =
    | { kind: 'svg'; markup: string; label: string }
    | { kind: 'image'; src: string; label: string };

/** Vector content stays sharp at any scale, so fitting may enlarge it. */
const SVG_MAX_FIT_ZOOM = 4;
const FALLBACK_SVG_SIZE = { width: 800, height: 600 };

/** The SVG's own size: its viewBox, or its width/height attributes. */
const svgSize = (markup: string) => {
    const viewBox = /\bviewBox\s*=\s*"([^"]+)"/i.exec(markup)?.[1].trim().split(/[\s,]+/).map(Number);
    if (viewBox && viewBox.length === 4 && viewBox[2] > 0 && viewBox[3] > 0) {
        return { width: viewBox[2], height: viewBox[3] };
    }
    const width = Number(/\bwidth\s*=\s*"([\d.]+)(?:px)?"/i.exec(markup)?.[1]);
    const height = Number(/\bheight\s*=\s*"([\d.]+)(?:px)?"/i.exec(markup)?.[1]);
    return width > 0 && height > 0 ? { width, height } : FALLBACK_SVG_SIZE;
};

interface MediaLightboxProps {
    media: LightboxMedia;
    onClose: () => void;
}

const MediaLightbox: React.FC<MediaLightboxProps> = ({ media, onClose }) => {
    const { t } = useTranslation();
    const modalLayerRef = useModalLayer('all', { onEscape: onClose });
    const closeRef = useRef<HTMLButtonElement>(null);
    const vectorSize = useMemo(() => (media.kind === 'svg' ? svgSize(media.markup) : null), [media]);
    const [imageSize, setImageSize] = useState<{ width: number; height: number } | null>(null);
    const contentSize = vectorSize ?? imageSize;
    const { stageRef, contentRef, fit, zoomBy } = useStagePanZoom({
        contentSize,
        maxFitZoom: media.kind === 'svg' ? SVG_MAX_FIT_ZOOM : 1,
    });

    // The keyboard goes to the dialog, and back where it was on close.
    useEffect(() => {
        const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        closeRef.current?.focus();
        return () => previous?.focus();
    }, []);

    return createPortal(
        <div className="media-lightbox" ref={modalLayerRef} role="dialog" aria-modal="true" aria-label={media.label}>
            <div ref={stageRef} className="media-lightbox-stage vw-stage--gesture">
                <div ref={contentRef} className="vw-stage-content">
                    {media.kind === 'svg' ? (
                        // The same markup the chat already shows: mermaid
                        // rendered it under `securityLevel: 'strict'`.
                        <div
                            className="media-lightbox-svg"
                            style={{ width: `${vectorSize?.width}px`, height: `${vectorSize?.height}px` }}
                            dangerouslySetInnerHTML={{ __html: media.markup }}
                        />
                    ) : (
                        <img
                            src={media.src}
                            alt={media.label}
                            draggable={false}
                            className="media-lightbox-image"
                            onLoad={(event) => {
                                const { naturalWidth, naturalHeight } = event.currentTarget;
                                if (naturalWidth > 0 && naturalHeight > 0) setImageSize({ width: naturalWidth, height: naturalHeight });
                            }}
                        />
                    )}
                </div>
            </div>
            <div className="media-lightbox-bar">
                <button type="button" className="ui-icon-button" onClick={() => zoomBy(1 / 1.25)} title={t('preview.zoomOut')} aria-label={t('preview.zoomOut')}>
                    <ZoomOut size={18} />
                </button>
                <button type="button" className="ui-icon-button" onClick={() => zoomBy(1.25)} title={t('preview.zoomIn')} aria-label={t('preview.zoomIn')}>
                    <ZoomIn size={18} />
                </button>
                <button type="button" className="ui-icon-button" onClick={() => fit()} title={t('preview.fitToScreen')} aria-label={t('preview.fitToScreen')}>
                    <Maximize2 size={16} />
                </button>
                {media.kind === 'image' && (
                    <a className="ui-icon-button" href={media.src} target="_blank" rel="noreferrer" title={t('preview.openInNewTab')} aria-label={t('preview.openInNewTab')}>
                        <ExternalLink size={16} />
                    </a>
                )}
                <button ref={closeRef} type="button" className="ui-icon-button" onClick={onClose} title={t('common.close')} aria-label={t('common.close')}>
                    <X size={18} />
                </button>
            </div>
        </div>,
        document.body,
    );
};

export default MediaLightbox;
