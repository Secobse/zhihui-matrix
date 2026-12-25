#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

APP_VERSION="${1:-$(node -p "require('./package.json').version")}"
TAG_NAME="v${APP_VERSION#v}"
APP_VERSION="${TAG_NAME#v}"
OUT_DIR="${ROOT_DIR}/src-tauri/target/release-assets/${TAG_NAME}"
INSTALL_LOCAL="${INSTALL_LOCAL:-true}"
PUBLISH_GITHUB="${PUBLISH_GITHUB:-true}"

echo "=== 智绘矩阵 (${TAG_NAME}) 本地双架构打包与发布流水线 ==="
rm -rf "${OUT_DIR}"
mkdir -p "${OUT_DIR}"

# Strip host machine username / absolute paths from compiled Mach-O panic tables
export RUSTFLAGS="--remap-path-prefix=${HOME}=/build/home --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/build/cargo --remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=/build/rustup --remap-path-prefix=${ROOT_DIR}=/build/src ${RUSTFLAGS:-}"
HOST_USER="$(id -un)"

pnpm build

build_arch() {
  local arch="$1"
  local target="$2"
  echo "--- [1/2] 构建 macOS ${arch} (${target}) ---"

  pnpm tauri build --target "${target}" --bundles app --config "{\"version\":\"${APP_VERSION}\"}"
  cargo build --release --manifest-path src-tauri/Cargo.toml --target "${target}" --bin zhihui-matrix-cli

  local app_dir="src-tauri/target/${target}/release/bundle/macos"
  local app_path="${app_dir}/智绘矩阵.app"
  local cli_bin="src-tauri/target/${target}/release/zhihui-matrix-cli"

  if strings "${app_path}/Contents/MacOS/zhihui-matrix" "${cli_bin}" | grep -F -q "/Users/${HOST_USER}"; then
    echo "[SECURITY ABORT] 编译产物仍包含本机用户名路径 /Users/${HOST_USER}，已阻断打包！" >&2
    exit 1
  fi

  cp "${cli_bin}" "${app_path}/Contents/MacOS/zhihui-matrix-cli"
  chmod +x "${app_path}/Contents/MacOS/zhihui-matrix-cli"
  codesign --force --deep --sign - --identifier org.secobse.zhihui-matrix "${app_path}"

  local staging
  staging="$(mktemp -d)"
  cp -R "${app_path}" "${staging}/"
  ln -s /Applications "${staging}/Applications"
  hdiutil create -volname "智绘矩阵" -srcfolder "${staging}" -ov -format UDZO \
    "${OUT_DIR}/ZhihuiMatrix_${APP_VERSION}_macos_${arch}.dmg" >/dev/null
  rm -rf "${staging}"

  ditto -c -k --sequesterRsrc --keepParent "${app_path}" \
    "${OUT_DIR}/ZhihuiMatrix_${APP_VERSION}_macos_${arch}.app.zip"

  tar -czf "${OUT_DIR}/zhihui-matrix-cli_${APP_VERSION}_macos_${arch}.tar.gz" \
    -C "src-tauri/target/${target}/release" zhihui-matrix-cli

  if [ "${arch}" = "arm64" ] && [ "${INSTALL_LOCAL}" = "true" ] && [ "$(uname -m)" = "arm64" ]; then
    echo "--- 同步更新本机 /Applications/智绘矩阵.app ---"
    rm -rf "/Applications/智绘矩阵.app"
    ditto "${app_path}" "/Applications/智绘矩阵.app"
  fi
}

build_arch "arm64" "aarch64-apple-darwin"
build_arch "x64" "x86_64-apple-darwin"

(
  cd "${OUT_DIR}"
  shasum -a 256 ZhihuiMatrix_* zhihui-matrix-cli_* > SHA256SUMS.txt
)

echo "=== 本地构建完成，产物清单 (${OUT_DIR}) ==="
ls -lh "${OUT_DIR}"

if [ "${PUBLISH_GITHUB}" = "true" ]; then
  echo "=== 发布 ${TAG_NAME} 至 GitHub Releases ==="
  git push origin main
  HEAD_SHA="$(git rev-parse HEAD)"

  if gh release view "${TAG_NAME}" >/dev/null 2>&1; then
    gh release upload "${TAG_NAME}" "${OUT_DIR}"/* --clobber
  else
    gh release create "${TAG_NAME}" "${OUT_DIR}"/* \
      --target "${HEAD_SHA}" \
      --title "智绘矩阵 ${TAG_NAME}" \
      --notes "$(cat <<EOF
## 智绘矩阵 (Zhihui Matrix) ${TAG_NAME} 首个开源版本

### 核心特性
- **代理与网络主控仪舱 (\`⌘1\`)**：原生 Concord 双守护免密切换（系统代理 / TUN 增强）、单引擎互斥避让、一键导入本机既有订阅、AI 独立分流组、公司内网静态 DNS 与 Tailscale \`100.64.0.0/10\` 无感直连保护、菜单栏实时网速与秒级网络急救。
- **Google AI 订阅额度矩阵 (\`⌘2\`)**：最多 10 账号 \`Gemini (5h/7d)\` 与 \`Claude/GPT (5h/7d)\` 四池同屏矩阵总览与卡片视图、本机默认 \`agy\` 只读纳管、免切号独立 Chrome Profile 隔离授权与 30 分钟智能免刷节流。
- **Prism Expressive v4.1 设计系统**：四级无框表面色阶、内置 14 套校准生产主题与一键日夜双生互切。

### 安装包选择指南
- **Apple Silicon (M1 / M2 / M3 / M4)**：下载 \`ZhihuiMatrix_${APP_VERSION}_macos_arm64.dmg\`
- **Intel Mac**：下载 \`ZhihuiMatrix_${APP_VERSION}_macos_x64.dmg\`
- **独立命令行工具**：下载对应架构的 \`zhihui-matrix-cli_${APP_VERSION}_macos_<arch>.tar.gz\`
- **完整性校验**：请对照 \`SHA256SUMS.txt\` 校验安装包 SHA-256 摘要
EOF
)"
  fi
  git fetch --tags origin
fi
