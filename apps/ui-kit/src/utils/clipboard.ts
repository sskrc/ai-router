export const copyTextToClipboard = async (text: string) => {
    const navigatorApi = globalThis.navigator;
    if (navigatorApi?.clipboard?.writeText) {
        try {
            await navigatorApi.clipboard.writeText(text);
            return true;
        } catch {
            // Fall back to the legacy path below.
        }
    }

    try {
        const textArea = document.createElement('textarea');
        textArea.value = text;
        textArea.setAttribute('readonly', 'true');
        textArea.style.position = 'fixed';
        textArea.style.left = '-9999px';
        textArea.style.top = '0';
        document.body.appendChild(textArea);
        textArea.focus();
        textArea.select();
        const copied = document.execCommand('copy');
        document.body.removeChild(textArea);
        return copied;
    } catch (error) {
        console.error('Failed to copy text to clipboard:', error);
        return false;
    }
};

export const copyBlobToClipboard = async (blob: Blob) => {
    const navigatorApi = globalThis.navigator as Navigator & {
        clipboard?: Navigator['clipboard'] & {
            write?: (items: ClipboardItem[]) => Promise<void>;
        };
    };

    if (navigatorApi?.clipboard?.write && typeof globalThis.ClipboardItem !== 'undefined') {
        try {
            await navigatorApi.clipboard.write([
                new ClipboardItem({
                    [blob.type || 'image/png']: blob,
                }),
            ]);
            return true;
        } catch (error) {
            console.error('Failed to copy image to clipboard:', error);
        }
    } else {
        console.error('Failed to copy image to clipboard: Clipboard image write API unavailable in this context');
    }
    return false;
};
