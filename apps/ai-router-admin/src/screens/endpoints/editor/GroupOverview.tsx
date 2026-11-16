import React from 'react';
import { Cpu } from 'lucide-react';
import styles from './GroupOverview.module.css';

/**
 * The GPUs side by side, each with the servers that use it.
 */
const GroupOverview: React.FC<{
    groups: { name: string; servers: string[] }[];
}> = ({ groups }) => {
    if (!groups.length) return null;
    return (
        <ul className={styles.list}>
            {groups.map((group) => (
                <li key={group.name} className={styles.group}>
                    <span className={styles.groupName}><Cpu size={14} aria-hidden="true" /> {group.name}</span>
                    <span className={styles.members}>{group.servers.join('・')}</span>
                </li>
            ))}
        </ul>
    );
};

export default GroupOverview;
