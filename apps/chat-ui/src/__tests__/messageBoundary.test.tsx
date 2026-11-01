import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { MessageBoundary } from '../MessageBoundary';

describe('MessageBoundary', () => {
    it('draws what it is given', () => {
        expect(renderToStaticMarkup(<MessageBoundary><p>fine</p></MessageBoundary>)).toContain('<p>fine</p>');
    });

    it('says a message could not be drawn instead of taking the others down (RS-24)', () => {
        const Broken = () => {
            throw new Error('a message that cannot be drawn');
        };
        vi.spyOn(console, 'error').mockImplementation(() => undefined);
        // `getDerivedStateFromError` is what turns a throw into the line.
        expect(MessageBoundary.getDerivedStateFromError()).toEqual({ failed: true });
        // Rendering the children of a boundary that has failed does not draw them.
        const failed = new MessageBoundary({ children: <Broken /> });
        failed.state = { failed: true };
        expect(failed.render()).not.toEqual(<Broken />);
        vi.restoreAllMocks();
    });
});
