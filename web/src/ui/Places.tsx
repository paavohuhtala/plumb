import { navigate, type Route } from "../route";
import { Icon, type IconName } from "./Icon";
import styles from "./Places.module.css";

export type Place = { route: Route; icon: IconName; name: string; summary: string };

/** A grid of cards, each opening a route. */
export function Places({ places }: { places: Place[] }) {
  return (
    <div className={styles.places}>
      {places.map((p) => (
        <button key={p.name} type="button" className={styles.place} onClick={() => navigate(p.route)}>
          <Icon name={p.icon} size={16} />
          <span className={styles.name}>{p.name}</span>
          <span className={styles.summary}>{p.summary}</span>
        </button>
      ))}
    </div>
  );
}
