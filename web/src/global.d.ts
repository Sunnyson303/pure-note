export {};

declare global {
  interface Window {
    __PURE_NOTE_DESKTOP__?: boolean;
    __pureNoteCommand?: (name: string) => boolean;
    __pureNoteBeginClose?: () => void;
    __pureNoteCloseResult?: unknown;
  }
}
