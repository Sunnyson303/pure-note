// 图片块：上传占位、重试与丢弃、宽度拖拽、说明文字。

import { useRef, useState } from "react";
import { Node } from "@tiptap/core";
import { NodeViewWrapper, ReactNodeViewRenderer } from "@tiptap/react";
import type { NodeViewProps } from "@tiptap/react";
import { resolveSrc } from "./imageUpload";

export interface ImageBlockOptions {
  onRetry: (uploadId: string) => void;
  onDiscard: (uploadId: string) => void;
}

const SRC_RE = /^(?:attachment:\/\/|\/api\/v1\/attachments\/)([0-9a-f]{64})$/;
const MIN_WIDTH = 80;

export const ImageBlock = Node.create<ImageBlockOptions>({
  name: "imageBlock",
  group: "block",
  atom: true,
  draggable: true,

  addOptions() {
    return { onRetry: () => undefined, onDiscard: () => undefined };
  },

  addAttributes() {
    return {
      src: { default: null },
      alt: { default: "" },
      caption: { default: "" },
      width: { default: null },
      uploadId: { default: null, rendered: false },
      error: { default: null, rendered: false },
    };
  },

  parseHTML() {
    return [
      {
        tag: "img[src]",
        getAttrs: (element) => {
          const src = (element as HTMLElement).getAttribute("src") ?? "";
          const match = SRC_RE.exec(src);
          if (!match) return false;
          return { src: `attachment://${match[1]}`, alt: (element as HTMLElement).getAttribute("alt") ?? "" };
        },
      },
    ];
  },

  renderHTML({ node }) {
    return ["img", { src: node.attrs.src, alt: node.attrs.alt }];
  },

  addNodeView() {
    const onRetry = this.options.onRetry;
    const onDiscard = this.options.onDiscard;
    return ReactNodeViewRenderer((props: NodeViewProps) => (
      <ImageView {...props} onRetry={onRetry} onDiscard={onDiscard} />
    ));
  },
});

function ImageView({
  node,
  selected,
  updateAttributes,
  onRetry,
  onDiscard,
}: NodeViewProps & ImageBlockOptions) {
  const imgRef = useRef<HTMLImageElement>(null);
  const [failedSrc, setFailedSrc] = useState<string | null>(null);
  const src = typeof node.attrs.src === "string" ? node.attrs.src : "";
  const alt = typeof node.attrs.alt === "string" ? node.attrs.alt : "";
  const caption = typeof node.attrs.caption === "string" ? node.attrs.caption : "";
  const width = typeof node.attrs.width === "number" ? node.attrs.width : null;
  const uploadId = typeof node.attrs.uploadId === "string" ? node.attrs.uploadId : null;
  const error = typeof node.attrs.error === "string" ? node.attrs.error : null;

  if (uploadId) {
    return (
      <NodeViewWrapper className="image-block" data-testid="image-pending" contentEditable={false}>
        <div className={`image-pending ${error ? "failed" : ""}`} role={error ? "alert" : "status"}>
          {error ? (
            <>
              <span>图片上传失败：{error}</span>
              <button type="button" className="btn" onClick={() => onRetry(uploadId)}>
                重试
              </button>
              <button type="button" className="btn" onClick={() => onDiscard(uploadId)}>
                移除
              </button>
            </>
          ) : (
            "正在上传图片…"
          )}
        </div>
      </NodeViewWrapper>
    );
  }

  const missing = !src || failedSrc === src;
  const startResize = (event: React.PointerEvent, dir: number) => {
    event.preventDefault();
    event.stopPropagation();
    const img = imgRef.current;
    if (!img) return;
    const startX = event.clientX;
    const startW = img.getBoundingClientRect().width || width || 400;
    const editorEl = img.closest(".ProseMirror");
    const max = editorEl ? editorEl.clientWidth || 800 : 800;
    let latest = Math.round(startW);
    const onMove = (e: PointerEvent) => {
      latest = Math.round(Math.min(max, Math.max(MIN_WIDTH, startW + (e.clientX - startX) * dir)));
      img.style.width = `${latest}px`;
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      updateAttributes({ width: latest });
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  return (
    <NodeViewWrapper
      className={`image-block ${selected ? "selected" : ""}`}
      data-testid="image-block"
      contentEditable={false}
    >
      <div className="image-wrap">
        {missing ? (
          <div className="image-missing" role="img" aria-label="图片缺失">
            图片缺失或无法加载
          </div>
        ) : (
          <img
            ref={imgRef}
            src={resolveSrc(src)}
            alt={alt || caption || ""}
            draggable={false}
            style={width ? { width } : undefined}
            onError={() => setFailedSrc(src)}
          />
        )}
        {selected && !missing ? (
          <>
            <span className="image-handle left" onPointerDown={(e) => startResize(e, -1)} />
            <span className="image-handle right" onPointerDown={(e) => startResize(e, 1)} />
          </>
        ) : null}
      </div>
      <input
        className="image-caption"
        placeholder="添加图片标题"
        aria-label="图片标题"
        value={caption}
        onChange={(event) => updateAttributes({ caption: event.target.value })}
        onKeyDown={(event) => event.stopPropagation()}
      />
    </NodeViewWrapper>
  );
}
