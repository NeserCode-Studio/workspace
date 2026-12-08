import { useRef, useState, type ChangeEvent, type ComponentProps } from "react";

type TextElement = HTMLInputElement | HTMLTextAreaElement;
type InputProps<T extends TextElement> = Pick<
  ComponentProps<"input">,
  "value" | "defaultValue"
> & {
  onChange?: (event: ChangeEvent<T>) => void;
  onCompositionStart?: (event: React.CompositionEvent<T>) => void;
  onCompositionEnd?: (event: React.CompositionEvent<T>) => void;
};

export function useCompositionInput<T extends TextElement>({
  value,
  onChange,
  onCompositionStart,
  onCompositionEnd,
}: InputProps<T>) {
  const composing = useRef(false);
  const committed = useRef<string | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  return {
    value: value === undefined ? undefined : (draft ?? value),
    onCompositionStart: (event: React.CompositionEvent<T>) => {
      composing.current = true;
      committed.current = null;
      setDraft(event.currentTarget.value);
      onCompositionStart?.(event);
    },
    onChange: (event: ChangeEvent<T>) => {
      if (composing.current || (event.nativeEvent as InputEvent).isComposing) {
        setDraft(event.currentTarget.value);
        return;
      }
      // Some WebViews emit the committed input again after compositionend.
      if (committed.current === event.currentTarget.value) {
        committed.current = null;
        return;
      }
      committed.current = null;
      onChange?.(event);
    },
    onCompositionEnd: (event: React.CompositionEvent<T>) => {
      composing.current = false;
      committed.current = event.currentTarget.value;
      setDraft(null);
      onChange?.({
        ...event,
        type: "change",
        target: event.currentTarget,
      } as ChangeEvent<T>);
      onCompositionEnd?.(event);
    },
  };
}
