import { describe, expect, it } from 'vitest';
import { createTurnController } from '../turnController';
import type { ViewStamp } from '../turnController';

describe('createTurnController', () => {
    it('a stamp stops showing on a switch, and coming back is not the same view', () => {
        const turns = createTurnController();
        const inA = turns.show('A');
        expect(turns.isShowing(inA)).toBe(true);
        turns.show('B');
        expect(turns.isShowing(inA)).toBe(false);
        const backInA = turns.show('A');
        expect(turns.isShowing(inA)).toBe(false);
        expect(turns.isShowing(backInA)).toBe(true);
    });

    it('a result that arrives after a switch does not touch the conversation now shown (PA-195)', async () => {
        const turns = createTurnController();
        let screen: string[] = ['A: may I download it?'];
        const draw = (stamp: ViewStamp, update: (current: string[]) => string[]) => {
            if (turns.isShowing(stamp)) screen = update(screen);
        };
        const clickedIn = turns.show('A');
        const answer = new Promise<string>((resolve) => setTimeout(() => resolve('A: executed'), 5));

        turns.show('B');
        screen = ['B: answer'];
        const result = await answer;
        draw(clickedIn, (current) => [...current, result]);

        expect(screen).toEqual(['B: answer']);
    });

    it('leaving a conversation leaves its turn: aborted, ended, and no longer live', async () => {
        const turns = createTurnController();
        turns.show('A');
        const turn = turns.begin('A', { content: 'so far' });
        expect(turns.isLive(turn)).toBe(true);
        expect(turn.answer.current.content).toBe('so far');

        turns.show('B');
        expect(turns.isLive(turn)).toBe(false);
        expect(turn.controller.signal.aborted).toBe(true);
        await expect(turn.ended).resolves.toBeUndefined();
        expect(turns.current()).toBeNull();
    });

    it('only the turn still being read lets go of the composer', () => {
        const turns = createTurnController();
        turns.show('A');
        const first = turns.begin('A');
        turns.show('B');
        const second = turns.begin('B');
        // The first turn's request settles late: it must not end the second.
        expect(turns.finish(first)).toBe(false);
        expect(turns.current()).toBe(second);
        expect(turns.isLive(second)).toBe(true);
        expect(turns.finish(second)).toBe(true);
        expect(turns.current()).toBeNull();
    });

    it('leave stops reading without a switch (stop, edit, unmount)', () => {
        const turns = createTurnController();
        const view = turns.show('A');
        expect(turns.leave()).toBeNull();
        const turn = turns.begin('A');
        expect(turns.leave()).toBe(turn);
        expect(turn.controller.signal.aborted).toBe(true);
        expect(turns.isLive(turn)).toBe(false);
        // The view itself has not moved.
        expect(turns.isShowing(view)).toBe(true);
    });

    it('a turn begun for a conversation that is not on screen is never live', () => {
        const turns = createTurnController();
        turns.show('B');
        const turn = turns.begin('A');
        expect(turns.isLive(turn)).toBe(false);
    });

    describe('settled (PA-194)', () => {
        const later = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

        it('is true at once when nothing is settling, and per conversation', async () => {
            const turns = createTurnController();
            expect(await turns.settled('A', 10)).toBe(true);
            turns.settle('A', new Promise(() => {}));
            expect(await turns.settled('B', 10)).toBe(true);
        });

        it('waits for the stop and the truncate of a conversation, however they end', async () => {
            const turns = createTurnController();
            const order: string[] = [];
            turns.settle('A', later(15).then(() => { order.push('stopped'); }));
            turns.settle('A', later(30).then(() => { order.push('truncated'); throw new Error('500'); }));
            expect(await turns.settled('A', 1000)).toBe(true);
            order.push('sent');
            expect(order).toEqual(['stopped', 'truncated', 'sent']);
            expect(await turns.settled('A', 1)).toBe(true);
        });

        it('gives up after the timeout while the server is still busy', async () => {
            const turns = createTurnController();
            turns.settle('A', new Promise(() => {}));
            expect(await turns.settled('A', 20)).toBe(false);
        });
    });
});
