// 图片校验、上传、attachment:// 地址解析。

import { ApiError, api } from "../api/client";

export const IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp", "image/avif"];
export const MAX_IMAGE_BYTES = 100 * 1024 * 1024;

export type CheckResult = { ok: true } | { ok: false; reason: string };

export function checkImageFile(file: { type: string; size: number }): CheckResult {
  if (!IMAGE_TYPES.includes(file.type)) return { ok: false, reason: "只支持 PNG、JPEG、GIF、WebP、AVIF 图片" };
  if (file.size === 0) return { ok: false, reason: "文件是空的" };
  if (file.size > MAX_IMAGE_BYTES) return { ok: false, reason: "图片超过 100MB 上限" };
  return { ok: true };
}

export function resolveSrc(src: string): string {
  const match = /^attachment:\/\/([0-9a-f]{64})$/.exec(src);
  if (match) return `/api/v1/attachments/${match[1]}`;
  return src;
}

export async function uploadImageFile(file: File): Promise<{ src: string; alt: string }> {
  const check = checkImageFile(file);
  if (!check.ok) throw new Error(check.reason);
  try {
    const att = await api.uploadImage(file, file.name || "image");
    return { src: att.reference, alt: att.filename };
  } catch (error) {
    if (error instanceof ApiError) {
      if (error.status === 413) throw new Error("图片太大，超过服务设置的上限", { cause: error });
      if (error.status === 415) throw new Error("文件内容不是支持的图片格式", { cause: error });
    }
    throw error;
  }
}
