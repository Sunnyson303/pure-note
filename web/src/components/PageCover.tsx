// 已有封面的显示、更换与移除。不提供"添加封面"入口。

import { useRef, useState } from "react";
import { IMAGE_TYPES, resolveSrc, uploadImageFile } from "../editor/imageUpload";

export interface PageCoverProps {
  cover: string;
  onChange: (cover: string) => void;
  onError: (message: string) => void;
}

export function PageCover({ cover, onChange, onError }: PageCoverProps) {
  const [shownFor, setShownFor] = useState(cover);
  const [failed, setFailed] = useState(false);
  const [uploading, setUploading] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  if (shownFor !== cover) {
    setShownFor(cover);
    setFailed(false);
  }
  if (!cover) return null;

  const onFile = async (file: File | undefined) => {
    if (!file) return;
    setUploading(true);
    try {
      const uploaded = await uploadImageFile(file);
      onChange(uploaded.src);
    } catch (error) {
      onError(error instanceof Error ? error.message : String(error));
    } finally {
      setUploading(false);
    }
  };

  return (
    <div className="page-cover" data-testid="page-cover">
      {failed ? (
        <div className="cover-missing">封面图片缺失或无法加载</div>
      ) : (
        <img src={resolveSrc(cover)} alt="" onError={() => setFailed(true)} />
      )}
      <div className="cover-actions">
        <button
          type="button"
          className="btn cover-btn"
          data-testid="cover-change"
          disabled={uploading}
          onClick={() => inputRef.current?.click()}
        >
          {uploading ? "上传中…" : "更换封面"}
        </button>
        <button
          type="button"
          className="btn cover-btn"
          data-testid="cover-remove"
          onClick={() => onChange("")}
        >
          移除封面
        </button>
      </div>
      <input
        ref={inputRef}
        type="file"
        accept={IMAGE_TYPES.join(",")}
        hidden
        data-testid="cover-input"
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          void onFile(file);
        }}
      />
    </div>
  );
}
