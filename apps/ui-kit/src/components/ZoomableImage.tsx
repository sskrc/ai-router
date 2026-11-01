import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import MediaLightbox from './MediaLightbox';

// An image that opens in MediaLightbox when it is tapped.
//
// With `href` it stays a link: a plain click or tap opens the lightbox, while
// a click with a modifier or the middle button still does what a link does
// (a new tab), and so does the link's own context menu.

interface ZoomableImageProps {
    src: string;
    alt: string;
    /** Class of the trigger (the link or the button around the image). */
    className?: string;
    /** Class of the image drawn in place. */
    imageClassName?: string;
    imageStyle?: React.CSSProperties;
    loading?: 'lazy' | 'eager';
    onError?: React.ReactEventHandler<HTMLImageElement>;
    /** Keep the trigger a link to this address. */
    href?: string;
    /** Drawn inside the trigger after the image (a caption). */
    children?: React.ReactNode;
}

const ZoomableImage: React.FC<ZoomableImageProps> = ({ src, alt, className, imageClassName, imageStyle, loading, onError, href, children }) => {
    const { t } = useTranslation();
    const [open, setOpen] = useState(false);
    const label = alt || t('preview.markdown.enlarge');
    const image = <img src={src} alt={alt} className={imageClassName} style={imageStyle} loading={loading} onError={onError} />;

    return (
        <>
            {href ? (
                <a
                    className={className}
                    href={href}
                    target="_blank"
                    rel="noreferrer"
                    title={t('preview.markdown.enlarge')}
                    onClick={(event) => {
                        if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
                        event.preventDefault();
                        setOpen(true);
                    }}
                >
                    {image}
                    {children}
                </a>
            ) : (
                <button
                    type="button"
                    className={className ?? 'ui-zoom-trigger'}
                    title={t('preview.markdown.enlarge')}
                    aria-label={`${t('preview.markdown.enlarge')}: ${label}`}
                    onClick={() => setOpen(true)}
                >
                    {image}
                    {children}
                </button>
            )}
            {open && <MediaLightbox media={{ kind: 'image', src, label }} onClose={() => setOpen(false)} />}
        </>
    );
};

export default ZoomableImage;
