import type { JobState } from '@sskrc/ai-router-types/userJobs';

/** Whether a job is still going: waiting its turn or running. A job that has ended (done, failed, canceled) is not. */
export const isActiveState = (state: JobState): boolean => state === 'pending' || state === 'running';
