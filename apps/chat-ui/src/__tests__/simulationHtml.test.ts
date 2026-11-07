import { describe, expect, it } from 'vitest';
import { routerSource } from '@sskrc/ai-router-types/testing/routerSource';
import { checkSimulationHtml, SIMULATION_MAX_CHARS } from '../useSimulationHtml';

// The page a simulation runs is at most what the tool may write
// (create_simulation, `harness/src/simulation.rs`). The frame that runs it, and
// the policy that frames it, are the app's (the web app's `simulationFrame`
// test).

describe('the simulation page', () => {
    it('is held to the tool\'s limit', () => {
        expect(routerSource('harness/src/simulation.rs')).toContain(`SIMULATION_MAX_BYTES: usize = ${SIMULATION_MAX_CHARS / 1024} * 1024`);
    });
});

describe('checkSimulationHtml', () => {
    it('takes a page within the limit and refuses the rest', () => {
        expect(checkSimulationHtml('<p>x</p>')).toEqual({ status: 'ready', html: '<p>x</p>' });
        expect(checkSimulationHtml('a'.repeat(SIMULATION_MAX_CHARS))).toMatchObject({ status: 'ready' });
        expect(checkSimulationHtml('a'.repeat(SIMULATION_MAX_CHARS + 1))).toEqual({ status: 'error' });
        expect(checkSimulationHtml('')).toEqual({ status: 'error' });
        expect(checkSimulationHtml(null)).toEqual({ status: 'error' });
    });
});
