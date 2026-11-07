// Keeps a render error to the part of the IDE that threw it: a compact message and a retry in its place.
import { Component, type ErrorInfo, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { errorMessage } from "../client";
import { Button } from "./Button";
import styles from "./ErrorBoundary.module.css";

/** Retrying forgets what the daemon answered and asks again, since the failure may lie in an answer in the cache. */
function Retry({ onRetry }: { onRetry: () => void }) {
  const client = useQueryClient();
  return (
    <Button
      onClick={() => {
        void client.resetQueries();
        onRetry();
      }}
    >
      Retry
    </Button>
  );
}

type Props = {
  /** What this boundary holds, as the message names it: "The sidebar", "This tab". */
  name: string;
  /** The boundary clears itself when this changes, such as the route of the tab it holds. */
  resetKey?: string;
  children: ReactNode;
};

type State = { error: Error | null; at?: string };

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null, at: this.props.resetKey };

  static getDerivedStateFromError(error: unknown): Partial<State> {
    return { error: error instanceof Error ? error : new Error(errorMessage(error)) };
  }

  static getDerivedStateFromProps(props: Props, state: State): Partial<State> | null {
    // A new reset key clears an error that belonged to the old one.
    if (state.at !== props.resetKey) return { error: null, at: props.resetKey };
    return null;
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(`${this.props.name} failed to render`, error, info.componentStack);
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div className={styles.failed} role="alert">
        <p className={styles.message}>
          {this.props.name} stopped working: {error.message}
        </p>
        <Retry onRetry={() => this.setState({ error: null })} />
      </div>
    );
  }
}
