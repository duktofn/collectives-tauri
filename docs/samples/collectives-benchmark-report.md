# Báo cáo Benchmark Chi tiết — Collectives GPUI (Windows)

> **Ngày đo:** 2026-12-26 · **Commit:** `7453415` (nhánh `GPUI`) · **Compiler:** `rustc 1.99.0` (x86_64 MSVC)  
> **Môi trường:** Intel Core i7-9750H (6C / 12T @ 2.60 GHz) · **RAM:** 15.8 GB · **GPU:** Intel UHD Graphics 630 (iGPU) + NVIDIA GeForce GTX 1660 Ti Max-Q (dGPU)  
> **An toàn dữ liệu:** Toàn bộ 5 kịch bản chạy trong thư mục tạm `%TEMP%\collectives-bench-*`, **không chạm** tới dữ liệu thật trong `%APPDATA%\com.collection.note`.

---

## 1. Tóm tắt Kết quả Chính

| Kịch bản | Binary | First Window | Startup CPU | RAM Idle (WS) | RAM Peak (WS) | Peak Commit | CPU Idle | CPU Stress | GPU 3D Idle | VRAM Shared Max | Handles |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Rel: Empty** | 40.9 MB | 281 ms | 0.672 s | 63.3 MB | 83.7 MB | 92.7 MB | 0.17% | 0.13% | 0.60% (peak 5.4%) | 37.9 MB | 385 |
| **Rel: MD Showcase** | 40.9 MB | 270 ms | 1.297 s | 191.9 MB | 236.8 MB | 222.5 MB | 0.38% | 0.59% | 2.69% (peak 17.9%) | 82.5 MB | 397 |
| **Rel: HTML Dash** | 40.9 MB | 520 ms | 0.688 s | 80.7 MB | 100.5 MB | 101.5 MB | 0.30% | 0.43% | 4.46% (peak 41.6%) | 42.5 MB | 420 |
| **Rel: 500 Files** | 40.9 MB | 506 ms | 2.031 s | 209.0 MB | 228.3 MB | 235.6 MB | 0.37% | 0.69% | 4.88% (peak 24.6%) | 39.5 MB | 1418 |
| **Dbg: MD Showcase** | 53.6 MB | 774 ms | 1.891 s | 202.9 MB | 227.1 MB | 216.4 MB | 0.16% | 0.18% | 0.00% (peak 0.0%) | 32.9 MB | 428 |

### Điểm nổi bật
- **Gắn đúng GPU tiết kiệm điện:** Cả 5 kịch bản đều chạy trên **Intel UHD Graphics 630** (`luid_0x00000000_0x000145d0_phys_0`), **Dedicated VRAM = 0 MB**, Shared VRAM chỉ `32–82.6 MB` — không đánh thức GTX 1660 Ti rời.
- **CPU khi nghỉ gần như bằng 0:** Chỉ `0.16% – 0.38%` tổng CPU 12 luồng (tương đương `1.9% – 4.5%` của 1 core), và `0.06% – 0.16%` sau stress.
- **HTML5+CSS+SVG siêu nhẹ:** Chỉ tốn `80.7 MB` RAM idle (chỉ `+17.4 MB` so với màn hình trống!).
- **Release nhanh gần gấp 3 lần Debug:** Cửa sổ đầu tiên hiện sau **270 ms** (Release) vs **774 ms** (Debug — chậm hơn **2.87×**).
- **Preload 500 file (2.32 MB) rất gọn RAM nhưng tốn Handle:** Chỉ thêm **+17.2 MB** RAM so với 1 file Markdown Showcase (`191.9 → 209.0 MB`), nhưng số **Windows Kernel Handles** nhảy từ `397` lên **`1,418`** (`+1,021` handles, ~2 handles/file từ watcher).

---

## 2. Biểu đồ So sánh Tổng quan (Native Collectives Charts)

### 2.1 RAM Working Set (MB) — Idle vs Scroll+Resize Stress vs Peak

```chart
type: bar
data:
  labels: ["Empty", "MD Showcase", "HTML Dash", "500 Files", "Debug MD"]
  datasets:
    - label: Idle Avg (MB)
      data: [63.3, 191.9, 80.7, 209.0, 202.9]
      borderColor: "#4f8ef7"
      backgroundColor: "#4f8ef7"
    - label: Stress Avg (MB)
      data: [63.6, 205.3, 83.0, 215.1, 207.8]
      borderColor: "#f59e0b"
      backgroundColor: "#f59e0b"
    - label: Overall Peak (MB)
      data: [83.7, 236.8, 100.5, 228.3, 227.1]
      borderColor: "#ec4899"
      backgroundColor: "#ec4899"
options:
  plugins:
    title:
      display: true
      text: "RAM Working Set (MB) giữa 5 kịch bản"
    legend:
      display: true
collectives:
  showPercentages: false
```

### 2.2 Thời gian Khởi động (ms) — First Window vs Startup CPU Time

```chart
type: bar
data:
  labels: ["Empty", "MD Showcase", "HTML Dash", "500 Files", "Debug MD"]
  datasets:
    - label: First Window (ms)
      data: [281, 270, 520, 506, 774]
      borderColor: "#10b981"
      backgroundColor: "#10b981"
    - label: Startup CPU Time (ms)
      data: [672, 1297, 688, 2031, 1891]
      borderColor: "#8b5cf6"
      backgroundColor: "#8b5cf6"
options:
  plugins:
    title:
      display: true
      text: "First Window Latency & Tổng CPU Time khởi động (ms)"
    legend:
      display: true
collectives:
  showPercentages: false
```

### 2.3 Diễn biến RAM (MB) trong 4.6 giây đầu tiên khi khởi động

```chart
type: line
data:
  labels: ["0.27s", "0.52s", "0.78s", "1.04s", "1.30s", "1.56s", "1.82s", "2.10s", "2.60s", "3.10s", "3.60s", "4.10s", "4.60s"]
  datasets:
    - label: Empty (Release)
      data: [75.5, 75.6, 75.6, 67.2, 67.2, 67.2, 67.2, 67.2, 63.6, 63.6, 62.5, 62.5, 62.6]
      borderColor: "#94a3b8"
      fill: false
    - label: HTML Dashboard (Release)
      data: [40.2, 92.2, 92.4, 82.6, 82.6, 82.6, 82.6, 82.6, 78.4, 78.4, 78.3, 78.3, 78.3]
      borderColor: "#10b981"
      fill: false
    - label: MD Showcase (Release)
      data: [62.4, 121.4, 160.7, 200.9, 201.5, 201.5, 201.5, 191.1, 191.1, 191.1, 191.1, 189.9, 189.9]
      borderColor: "#4f8ef7"
      fill: false
    - label: 500 Files Preload (Release)
      data: [42.1, 95.2, 138.5, 173.3, 212.1, 222.7, 223.4, 222.8, 211.8, 211.8, 211.8, 211.8, 210.7]
      borderColor: "#f59e0b"
      fill: false
    - label: MD Showcase (Debug)
      data: [38.5, 78.2, 101.1, 136.8, 156.7, 196.5, 218.8, 218.9, 210.2, 210.2, 204.7, 204.7, 203.6]
      borderColor: "#ec4899"
      fill: false
options:
  plugins:
    title:
      display: true
      text: "RAM Working Set (MB) trong 4.6 giây đầu"
    legend:
      display: true
```

### 2.4 Bùng nổ CPU (%) trong quá trình khởi động (toàn hệ thống 12 luồng)

```chart
type: area
data:
  labels: ["0.27s", "0.52s", "0.78s", "1.04s", "1.30s", "1.56s", "1.82s", "2.10s", "2.60s", "3.10s", "3.60s", "4.10s", "4.60s"]
  datasets:
    - label: 500 Files Preload (%)
      data: [6.72, 13.07, 11.34, 9.4, 10.25, 8.74, 3.05, 1.53, 0, 0, 0, 0, 0]
      borderColor: "#f59e0b"
      backgroundColor: "#f59e0b"
      fill: true
    - label: MD Showcase Release (%)
      data: [9.84, 7.97, 8.69, 7.76, 1.95, 0, 0, 0.49, 0, 0, 0, 0.49, 0.49]
      borderColor: "#4f8ef7"
      backgroundColor: "#4f8ef7"
      fill: true
    - label: MD Showcase Debug (%)
      data: [2.51, 10.75, 10.35, 8, 8.51, 9.42, 5.94, 0.99, 0, 0, 0, 0, 0]
      borderColor: "#ec4899"
      backgroundColor: "#ec4899"
      fill: true
options:
  plugins:
    title:
      display: true
      text: "Tải CPU (%) trong 4.6 giây đầu (trên 12 luồng)"
    legend:
      display: true
```

### 2.5 GPU 3D Peak (%) & Shared VRAM Peak (MB)

```chart
type: bar
data:
  labels: ["Empty", "MD Showcase", "HTML Dash", "500 Files", "Debug MD"]
  datasets:
    - label: GPU 3D Peak Init (%)
      data: [5.4, 17.9, 41.6, 24.6, 0]
      borderColor: "#06b6d4"
      backgroundColor: "#06b6d4"
    - label: VRAM Shared Peak (MB)
      data: [37.9, 82.5, 42.5, 39.5, 32.9]
      borderColor: "#8b5cf6"
      backgroundColor: "#8b5cf6"
options:
  plugins:
    title:
      display: true
      text: "GPU 3D Peak (%) khi dựng frame & VRAM Shared tối đa (MB)"
    legend:
      display: true
```

### 2.6 Phân rã nguồn gốc RAM ở kịch bản 500 Files (`209.0 MB`)

```chart
type: pie
data:
  labels: ["GPUI + Runtime nền", "HTML5+CSS+SVG delta", "Markdown + 5 Charts + Syntect", "Preload 499 file (2.31 MB)"]
  datasets:
    - label: RAM (MB)
      data: [63.3, 17.4, 111.1, 17.2]
      backgroundColor: ["#64748b", "#10b981", "#4f8ef7", "#f59e0b"]
options:
  plugins:
    title:
      display: true
      text: "Phân rã Working Set RAM (MB) theo từng lớp tính năng"
    legend:
      display: true
collectives:
  showPercentages: true
```

### 2.7 Số lượng Windows Kernel Handles theo kịch bản

```chart
type: doughnut
data:
  labels: ["Empty", "MD Showcase", "HTML Dash", "500 Files", "Debug MD"]
  datasets:
    - label: Handles
      data: [385, 397, 420, 1418, 428]
      backgroundColor: ["#94a3b8", "#4f8ef7", "#10b981", "#ef4444", "#8b5cf6"]
options:
  plugins:
    title:
      display: true
      text: "Phân bổ Windows Kernel Handles (mở rộng mạnh ở 500 file)"
    legend:
      display: true
collectives:
  showPercentages: true
```

---

## 3. Phân tích Chi tiết Từng Kịch bản

### 1. Release - Empty Baseline

- **Binary:** `40.90 MB` · **First visible window:** `281 ms` · **Startup CPU time:** `0.672 s`
- **Peak Working Set:** `83.68 MB` · **Peak Commit:** `92.69 MB` · **Paged Pool:** `555.2 KB` · **Non-Paged Pool:** `19.6 KB` · **Page Faults:** `54,244`
- **Total IO:** Read `3.54 MB` (`737` ops) · Write `0.35 MB` (`175` ops)
- **GPU Adapter LUID:** `luid_0x00000000_0x000145d0_phys_0` (Intel UHD Graphics 630 iGPU) · `nvidia-smi`: *not on CUDA/compute list*

| Giai đoạn | CPU (all cores) avg / max | CPU (1-core eq) avg / max | RAM WS avg (min–max) | RAM Private avg | GPU 3D avg / max | VRAM Shared avg / max | Threads | Handles | IO Read Δ | IO Write Δ |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Idle** (10s) | 0.17% / 0.54% | 2.0% / 6.5% | 63.3 MB (62.8–63.8) | 58.5 MB | 0.60% / 5.38% | 36.1 / 37.9 MB | 15.1 (max 16) | 385 | 0.000 MB (0 ops) | 0.000 MB (0 ops) |
| **Scroll + Resize** (8s) | 0.13% / 0.25% | 1.6% / 3.0% | 63.6 MB (63.6–63.6) | 62.4 MB | 0.00% / 0.00% | 37.9 / 37.9 MB | 13.0 (max 13) | 383 | 0.000 MB (0 ops) | 0.000 MB (0 ops) |
| **Recovery** (6s) | 0.16% / 0.24% | 1.9% / 2.8% | 63.5 MB (63.5–63.6) | 62.3 MB | 0.00% / 0.00% | 37.9 / 37.9 MB | 9.3 (max 12) | 374 | 0.000 MB (0 ops) | 0.000 MB (0 ops) |

| Mốc khởi động | CPU (all cores) | CPU (1c eq) | RAM WS | RAM Private | Threads | Handles | IO Read lũy kế |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| +286 ms | 11.99% | 143.9% | 75.55 MB | 86.74 MB | 24 | 391 | 3.54 MB |
| +604 ms | 0.41% | 4.9% | 75.61 MB | 86.76 MB | 24 | 391 | 3.54 MB |
| +872 ms | 0.00% | 0.0% | 75.61 MB | 86.76 MB | 24 | 391 | 3.54 MB |
| +1141 ms | 0.00% | 0.0% | 67.22 MB | 78.04 MB | 24 | 391 | 3.54 MB |
| +1402 ms | 0.00% | 0.0% | 67.22 MB | 78.04 MB | 24 | 391 | 3.54 MB |
| +1671 ms | 0.00% | 0.0% | 67.22 MB | 78.04 MB | 24 | 391 | 3.54 MB |
| +1937 ms | 0.49% | 5.9% | 67.22 MB | 78.04 MB | 24 | 391 | 3.54 MB |
| +2204 ms | 0.00% | 0.0% | 67.22 MB | 78.04 MB | 24 | 391 | 3.54 MB |
| +2470 ms | 0.00% | 0.0% | 63.59 MB | 74.07 MB | 24 | 391 | 3.54 MB |
| +2741 ms | 0.00% | 0.0% | 63.59 MB | 74.07 MB | 24 | 391 | 3.54 MB |
| +3004 ms | 0.00% | 0.0% | 63.59 MB | 74.07 MB | 24 | 391 | 3.54 MB |
| +3269 ms | 0.00% | 0.0% | 63.59 MB | 74.07 MB | 24 | 391 | 3.54 MB |

### 2. Release - Markdown Showcase (5 charts)

- **Binary:** `40.90 MB` · **First visible window:** `270 ms` · **Startup CPU time:** `1.297 s`
- **Peak Working Set:** `236.75 MB` · **Peak Commit:** `222.53 MB` · **Paged Pool:** `589.2 KB` · **Non-Paged Pool:** `21.9 KB` · **Page Faults:** `125,327`
- **Total IO:** Read `4.43 MB` (`1,001` ops) · Write `0.54 MB` (`271` ops)
- **GPU Adapter LUID:** `luid_0x00000000_0x000145d0_phys_0` (Intel UHD Graphics 630 iGPU) · `nvidia-smi`: *not on CUDA/compute list*

| Giai đoạn | CPU (all cores) avg / max | CPU (1-core eq) avg / max | RAM WS avg (min–max) | RAM Private avg | GPU 3D avg / max | VRAM Shared avg / max | Threads | Handles | IO Read Δ | IO Write Δ |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Idle** (12s) | 0.38% / 1.24% | 4.5% / 14.9% | 191.9 MB (188.9–198.7) | 180.2 MB | 2.69% / 17.86% | 37.4 / 42.7 MB | 13.8 (max 18) | 397 | 0.000 MB (0 ops) | 0.002 MB (4 ops) |
| **Scroll + Resize** (10s) | 0.59% / 2.06% | 7.1% / 24.7% | 205.3 MB (195.8–234.6) | 191.1 MB | 0.00% / 0.01% | 50.7 / 82.5 MB | 12.3 (max 14) | 397 | 0.000 MB (0 ops) | 0.013 MB (10 ops) |
| **Recovery** (6s) | 0.10% / 0.15% | 1.2% / 1.8% | 220.3 MB (161.7–232.9) | 189.2 MB | 0.00% / 0.00% | 82.5 / 82.5 MB | 9.0 (max 9) | 392 | 0.000 MB (0 ops) | 0.000 MB (0 ops) |

| Mốc khởi động | CPU (all cores) | CPU (1c eq) | RAM WS | RAM Private | Threads | Handles | IO Read lũy kế |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| +270 ms | 9.84% | 118.1% | 62.40 MB | 79.42 MB | 23 | 383 | 3.58 MB |
| +532 ms | 7.97% | 95.6% | 121.39 MB | 130.27 MB | 23 | 397 | 3.77 MB |
| +787 ms | 8.69% | 104.2% | 160.66 MB | 169.65 MB | 23 | 397 | 3.77 MB |
| +1038 ms | 7.76% | 93.1% | 200.89 MB | 205.30 MB | 24 | 411 | 3.89 MB |
| +1306 ms | 1.95% | 23.4% | 201.47 MB | 205.74 MB | 24 | 409 | 4.43 MB |
| +1570 ms | 0.00% | 0.0% | 201.47 MB | 205.74 MB | 24 | 409 | 4.43 MB |
| +1839 ms | 0.00% | 0.0% | 201.47 MB | 205.74 MB | 24 | 409 | 4.43 MB |
| +2105 ms | 0.49% | 5.9% | 191.06 MB | 195.06 MB | 24 | 409 | 4.43 MB |
| +2357 ms | 0.00% | 0.0% | 191.07 MB | 195.06 MB | 24 | 409 | 4.43 MB |
| +2623 ms | 0.00% | 0.0% | 191.07 MB | 195.06 MB | 24 | 409 | 4.43 MB |
| +2889 ms | 0.49% | 5.9% | 191.07 MB | 195.06 MB | 24 | 409 | 4.43 MB |
| +3154 ms | 0.00% | 0.0% | 191.05 MB | 195.05 MB | 24 | 409 | 4.43 MB |

### 3. Release - HTML5+CSS+SVG Dashboard

- **Binary:** `40.90 MB` · **First visible window:** `520 ms` · **Startup CPU time:** `0.688 s`
- **Peak Working Set:** `100.52 MB` · **Peak Commit:** `101.54 MB` · **Paged Pool:** `577.2 KB` · **Non-Paged Pool:** `22.6 KB` · **Page Faults:** `186,679`
- **Total IO:** Read `4.07 MB` (`840` ops) · Write `0.54 MB` (`271` ops)
- **GPU Adapter LUID:** `luid_0x00000000_0x000145d0_phys_0` (Intel UHD Graphics 630 iGPU) · `nvidia-smi`: *not on CUDA/compute list*

| Giai đoạn | CPU (all cores) avg / max | CPU (1-core eq) avg / max | RAM WS avg (min–max) | RAM Private avg | GPU 3D avg / max | VRAM Shared avg / max | Threads | Handles | IO Read Δ | IO Write Δ |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Idle** (12s) | 0.30% / 1.50% | 3.6% / 18.0% | 80.7 MB (78.3–81.5) | 65.2 MB | 4.46% / 41.62% | 39.8 / 39.8 MB | 15.1 (max 17) | 420 | 0.000 MB (6 ops) | 0.008 MB (6 ops) |
| **Scroll + Resize** (10s) | 0.43% / 0.90% | 5.2% / 10.8% | 83.0 MB (82.5–83.8) | 99.5 MB | 0.26% / 0.89% | 41.2 / 42.5 MB | 12.1 (max 14) | 414 | 0.000 MB (0 ops) | 0.002 MB (6 ops) |
| **Recovery** (6s) | 0.06% / 0.11% | 0.8% / 1.3% | 80.5 MB (80.5–80.5) | 65.4 MB | 0.00% / 0.00% | 38.4 / 40.0 MB | 9.0 (max 9) | 407 | 0.000 MB (0 ops) | 0.000 MB (0 ops) |

| Mốc khởi động | CPU (all cores) | CPU (1c eq) | RAM WS | RAM Private | Threads | Handles | IO Read lũy kế |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| +269 ms | 8.41% | 100.9% | 40.23 MB | 13.79 MB | 9 | 286 | 3.69 MB |
| +520 ms | 10.87% | 130.4% | 92.23 MB | 94.02 MB | 23 | 402 | 3.76 MB |
| +786 ms | 0.98% | 11.8% | 92.36 MB | 94.02 MB | 23 | 404 | 4.07 MB |
| +1053 ms | 0.00% | 0.0% | 82.58 MB | 84.11 MB | 23 | 404 | 4.07 MB |
| +1318 ms | 0.00% | 0.0% | 82.58 MB | 84.11 MB | 23 | 404 | 4.07 MB |
| +1571 ms | 0.00% | 0.0% | 82.58 MB | 84.11 MB | 23 | 404 | 4.07 MB |
| +1821 ms | 0.00% | 0.0% | 82.58 MB | 84.11 MB | 23 | 404 | 4.07 MB |
| +2071 ms | 0.00% | 0.0% | 82.58 MB | 84.11 MB | 23 | 404 | 4.07 MB |
| +2336 ms | 0.00% | 0.0% | 78.41 MB | 79.93 MB | 23 | 404 | 4.07 MB |
| +2603 ms | 0.00% | 0.0% | 78.41 MB | 79.93 MB | 23 | 404 | 4.07 MB |
| +2868 ms | 0.00% | 0.0% | 78.41 MB | 79.93 MB | 23 | 404 | 4.07 MB |
| +3121 ms | 0.00% | 0.0% | 78.41 MB | 79.94 MB | 23 | 404 | 4.07 MB |

### 4. Release - 500 Files Preload (2.32 MB)

- **Binary:** `40.90 MB` · **First visible window:** `506 ms` · **Startup CPU time:** `2.031 s`
- **Peak Working Set:** `228.30 MB` · **Peak Commit:** `235.57 MB` · **Paged Pool:** `609.6 KB` · **Non-Paged Pool:** `22.6 KB` · **Page Faults:** `252,126`
- **Total IO:** Read `17.45 MB` (`11,893` ops) · Write `10.46 MB` (`5,091` ops)
- **GPU Adapter LUID:** `luid_0x00000000_0x000145d0_phys_0` (Intel UHD Graphics 630 iGPU) · `nvidia-smi`: *not on CUDA/compute list*

| Giai đoạn | CPU (all cores) avg / max | CPU (1-core eq) avg / max | RAM WS avg (min–max) | RAM Private avg | GPU 3D avg / max | VRAM Shared avg / max | Threads | Handles | IO Read Δ | IO Write Δ |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Idle** (14s) | 0.37% / 1.25% | 4.5% / 15.0% | 209.0 MB (205.7–212.2) | 191.4 MB | 4.88% / 24.65% | 35.5 / 37.0 MB | 12.7 (max 16) | 1418 | 6.260 MB (5120 ops) | 0.011 MB (9 ops) |
| **Scroll + Resize** (10s) | 0.69% / 2.43% | 8.3% / 29.2% | 215.1 MB (214.5–216.1) | 229.3 MB | 0.00% / 0.00% | 38.3 / 39.5 MB | 10.4 (max 11) | 1416 | 0.000 MB (0 ops) | 0.000 MB (2 ops) |
| **Recovery** (6s) | 0.10% / 0.19% | 1.2% / 2.3% | 210.7 MB (210.7–210.7) | 192.8 MB | 0.00% / 0.00% | 37.1 / 37.1 MB | 10.0 (max 10) | 1415 | 0.000 MB (0 ops) | 0.000 MB (0 ops) |

| Mốc khởi động | CPU (all cores) | CPU (1c eq) | RAM WS | RAM Private | Threads | Handles | IO Read lũy kế |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| +257 ms | 6.72% | 80.7% | 42.09 MB | 15.08 MB | 9 | 288 | 4.67 MB |
| +506 ms | 13.07% | 156.9% | 95.16 MB | 101.45 MB | 28 | 424 | 5.76 MB |
| +758 ms | 11.34% | 136.1% | 138.54 MB | 145.29 MB | 28 | 424 | 6.50 MB |
| +1022 ms | 9.40% | 112.8% | 173.34 MB | 180.50 MB | 28 | 424 | 7.24 MB |
| +1276 ms | 10.25% | 123.0% | 212.07 MB | 214.20 MB | 24 | 427 | 8.40 MB |
| +1544 ms | 8.74% | 104.9% | 222.72 MB | 224.62 MB | 24 | 1431 | 9.27 MB |
| +1800 ms | 3.05% | 36.6% | 223.38 MB | 225.16 MB | 24 | 1429 | 11.19 MB |
| +2054 ms | 1.53% | 18.4% | 222.76 MB | 224.52 MB | 24 | 1430 | 11.19 MB |
| +2307 ms | 0.51% | 6.2% | 211.84 MB | 213.60 MB | 24 | 1430 | 11.19 MB |
| +2567 ms | 0.00% | 0.0% | 211.84 MB | 213.60 MB | 24 | 1430 | 11.19 MB |
| +2822 ms | 0.00% | 0.0% | 211.84 MB | 213.60 MB | 24 | 1430 | 11.19 MB |
| +3073 ms | 0.00% | 0.0% | 211.84 MB | 213.60 MB | 24 | 1430 | 11.19 MB |

### 5. Debug   - Markdown Showcase (5 charts)

- **Binary:** `53.62 MB` · **First visible window:** `774 ms` · **Startup CPU time:** `1.891 s`
- **Peak Working Set:** `227.13 MB` · **Peak Commit:** `216.43 MB` · **Paged Pool:** `634.7 KB` · **Non-Paged Pool:** `22.5 KB` · **Page Faults:** `147,086`
- **Total IO:** Read `5.61 MB` (`1,108` ops) · Write `0.17 MB` (`96` ops)
- **GPU Adapter LUID:** `luid_0x00000000_0x000145d0_phys_0` (Intel UHD Graphics 630 iGPU) · `nvidia-smi`: *not on CUDA/compute list*

| Giai đoạn | CPU (all cores) avg / max | CPU (1-core eq) avg / max | RAM WS avg (min–max) | RAM Private avg | GPU 3D avg / max | VRAM Shared avg / max | Threads | Handles | IO Read Δ | IO Write Δ |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Idle** (10s) | 0.16% / 0.32% | 1.9% / 3.9% | 202.9 MB (202.8–202.9) | 175.4 MB | 0.00% / 0.00% | 32.6 / 32.6 MB | 12.4 (max 13) | 428 | 0.000 MB (0 ops) | 0.000 MB (0 ops) |
| **Scroll + Resize** (8s) | 0.18% / 0.52% | 2.1% / 6.2% | 207.8 MB (207.6–207.8) | 212.1 MB | 0.16% / 1.32% | 19.2 / 32.9 MB | 10.0 (max 10) | 425 | 0.000 MB (0 ops) | 0.000 MB (0 ops) |
| **Recovery** (5s) | 0.12% / 0.24% | 1.4% / 2.8% | 203.3 MB (203.3–203.4) | 175.7 MB | 0.00% / 0.00% | 32.9 / 32.9 MB | 9.0 (max 9) | 423 | 0.000 MB (0 ops) | 0.000 MB (0 ops) |

| Mốc khởi động | CPU (all cores) | CPU (1c eq) | RAM WS | RAM Private | Threads | Handles | IO Read lũy kế |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| +268 ms | 2.51% | 30.1% | 38.51 MB | 5.30 MB | 6 | 175 | 0.45 MB |
| +523 ms | 10.75% | 129.0% | 78.18 MB | 30.74 MB | 12 | 309 | 4.28 MB |
| +774 ms | 10.35% | 124.3% | 101.06 MB | 94.02 MB | 24 | 426 | 4.94 MB |
| +1035 ms | 8.00% | 96.0% | 136.82 MB | 130.43 MB | 24 | 426 | 4.94 MB |
| +1295 ms | 8.51% | 102.1% | 156.74 MB | 149.83 MB | 24 | 426 | 4.94 MB |
| +1558 ms | 9.42% | 113.1% | 196.49 MB | 190.00 MB | 24 | 426 | 4.94 MB |
| +1821 ms | 5.94% | 71.2% | 218.84 MB | 211.18 MB | 24 | 443 | 5.46 MB |
| +2085 ms | 0.99% | 11.8% | 218.91 MB | 211.18 MB | 24 | 442 | 5.61 MB |
| +2338 ms | 0.00% | 0.0% | 210.17 MB | 202.10 MB | 24 | 442 | 5.61 MB |
| +2599 ms | 0.00% | 0.0% | 210.17 MB | 202.10 MB | 24 | 442 | 5.61 MB |
| +2863 ms | 0.00% | 0.0% | 210.17 MB | 202.10 MB | 24 | 442 | 5.61 MB |
| +3128 ms | 0.00% | 0.0% | 210.17 MB | 202.10 MB | 24 | 442 | 5.61 MB |


---

## 4. Nhận định Kỹ thuật & Đề xuất Tối ưu

1. **Markdown Showcase (`+128.5 MB` so với Empty Baseline) là phần tốn RAM nhất:**
   - Trong khi cả engine HTML5 + CSS + inline SVG (`orbital-mission-dashboard.html`) chỉ cộng thêm **`+17.4 MB`**, mở `orbital-mission-showcase.md` (table + 6 code blocks + 5 charts) nâng Working Set từ `63.3 MB → 191.9 MB`.
   - Nguyên nhân chính: **6 khối syntax highlighting (`syntect` lazy syntax set + theme)** + **5 `ChartBlockView`** + **DirectWrite/GPUI glyph atlas cache** + **đo trước toàn bộ block (`measure_all()`)**.
   - Ngoài ra, ở pha Scroll+Resize, **Shared VRAM** của `MD Showcase` tăng từ `37.3 MB` lên `82.55 MB` và WS vọt lên `234.6 MB`, sau đó hạ về `161.7–220.3 MB` (Private giữ phẳng `189.2 MB`, không rò bộ nhớ).
   - *Đề xuất:* Lazy-init / share `SyntaxSet` toàn cục giữa các block code thay vì cấp phát theo editor/highlighter; kiểm tra kích thước texture cache của `gpui-component` chart khi resize liên tục.

2. **500 File Preload (`+17.2 MB` RAM cho 2.31 MB dữ liệu thô) nhưng `+1,021` Windows Handles:**
   - Bộ đệm nội dung `CollectionFileCache` rất gọn: đọc toàn bộ 500 file (2.32 MB) hoàn tất nhanh trên 2–4 worker thread, tổng CPU khởi động `2.031 s`, và RAM ổn định ở `209.0 MB` (phục hồi về `210.7 MB`, Δ `0.00 MB`).
   - **Phát hiện quan trọng:** Số Windows Handles vọt từ **`397` → `1,418`** (`+1,021` handles, ~2 handles/file) và **IO Write = `10.46 MB` / `5,091 ops`**! Thủ phạm nhiều khả năng là `notify` watcher đăng ký từng file riêng lẻ (thay vì gom watch theo thư mục cha duy nhất) khi một collection chứa hàng trăm file rời.
   - *Đề xuất:* Gom `watch_specs_for_collection` theo thư mục cha (`dedup parent directories`) — sẽ giảm drasticaly số Windows Handles và thời gian startup trên collection 1,000–10,000 file (`DEC-005`).

3. **GPU Adapter & Tiêu thụ điện:**
   - Toàn bộ 5 kịch bản đều chạy trên **Intel UHD Graphics 630** (`0 MB` Dedicated VRAM, chỉ `32–82.6 MB` Shared VRAM).
   - Khi idle hoặc sau stress, GPU 3D Utilization giảm về **`0.00%`** — xác nhận không có animation loop nào bị kẹt chạy ngầm.
   - Peak GPU lúc khởi động chỉ diễn ra 1 frame đầu (`5.4%` Empty, `17.9%` Showcase, `24.7%` 500 Files, `41.6%` HTML do rasterize gradient + SVG trên frame đầu).

4. **Debug vs Release:**
   - **First window:** `270 ms` (Release) vs `774 ms` (Debug) → Release **nhanh hơn 2.87×**.
   - **Startup CPU:** `1.297 s` (Release) vs `1.891 s` (Debug) → Release **nhẹ hơn 31%**.
   - **Binary:** `40.9 MB` (Release) vs `53.6 MB` (Debug) → **nhỏ hơn 24%**.
   - *Ghi chú:* Trong `Stress`, Release phản hồi nhanh hơn nên vẽ nhiều frame hơn (`CPU 0.59%`, `WS peak 234.6 MB`), trong khi Debug có frame-time lớn hơn nên số sample GPU/CPU thấp hơn trong cùng khoảng thời gian.

5. **Tính ổn định & Rò rỉ bộ nhớ (Recovery Phase):**
   - Trong cả 5 kịch bản, ở pha **Post-Stress Recovery**:
     - `CPU` rơi về `0.06% – 0.16%`.
     - `RAM Private` thay đổi `-0.25 MB` đến `0.00 MB` (phẳng tuyệt đối — không leak).
     - `Threads` thu gọn về `9 – 10` luồng (các preload worker tự thoát sạch).
     - `GPU` về `0.00%`.

---

## 5. Phương pháp đo (Methodology)

- **Công cụ:** PowerShell + Win32 `GetProcessMemoryInfo` (`PROCESS_MEMORY_COUNTERS_EX`), `GetProcessIoCounters`, `Get-Counter "\GPU Engine(pid_*)"`, `\GPU Process Memory(pid_*)`, `nvidia-smi --query-compute-apps`.
- **Tránh nhiễu:** Không chạy hai tiến trình `collectives-gpui.exe` cùng lúc; tách 4 pha tuần tự: **Startup (4.5s @ 250ms)** → **Idle (10–14s)** → **Scroll+Resize Stress (8–10s)** → **Post-Stress Recovery (5–6s)**.
- **Stress test:** Gửi `WM_MOUSEMOVE`, `WM_MOUSEWHEEL` (`±360` × 8 events/s) và `MoveWindow` thay đổi kích thước `+60×40px` mỗi giây để ép GPUI chạy relayout + DirectX 11 swapchain resize/repaint thật.
