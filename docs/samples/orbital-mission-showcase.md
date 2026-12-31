# Trạm Quỹ đạo Helios-7 — Sổ tay Kiểm tra Đầy đủ Định dạng

> Tài liệu mẫu tổng hợp **tất cả định dạng đặc biệt** của Collectives (chủ đề: *Sứ mệnh Trạm Quỹ đạo Helios-7*) để kiểm tra nhanh chế độ **Write**, **Read**, **Source**, phím tắt soạn thảo và hiển thị trực quan.

---

## 1. Hệ thống Tiêu đề (Heading H1 – H6)

Kiểm tra kích thước, độ đậm (Semi Bold / Bold), ẩn-hiện dấu `#` khi đặt con trỏ vào dòng ở chế độ Write, phím tắt `Ctrl+1`…`Ctrl+6` / `Ctrl+0`, và bảng mục lục **Outline**.

### H3 — Phân khu Điều khiển Quỹ đạo
#### H4 — Cảm biến Nhiệt & Bức xạ
##### H5 — Nhật ký Kênh Dự phòng
###### H6 — Mã Hiệu chuẩn Nội bộ `HL7-CAL-09`

---

## 2. Định dạng Inline, Lồng nhau & Ký tự Thoát

- Chữ **in đậm bằng dấu sao** và __in đậm bằng gạch dưới__.
- Chữ *in nghiêng bằng dấu sao* và _in nghiêng bằng gạch dưới_.
- Kết hợp ***vừa in đậm vừa in nghiêng***, hoặc **đậm có *nghiêng lồng* bên trong**.
- Văn bản ~~đã gạch ngang (strikethrough)~~ khi hoàn tất hiệu chỉnh cũ.
- Mã nội dòng (inline code): `orbit.computeDeltaV(408.5)` và dạng hai backtick chứa backtick bên trong: ``echo `uptime` ``.
- Ký tự thoát không bị format: \*không nghiêng\*, \*\*không đậm\*\*, \`không phải code\`.
- Gợi ý test phím tắt: bôi đen chữ `Helios-7` rồi nhấn `Ctrl+B` hai lần liên tiếp, hoặc `Ctrl+B` rồi `Ctrl+I`, hoặc `Ctrl+E`.

---

## 3. Liên kết Markdown, WikiLink, Block Reference & Footnote

### 3.1 Liên kết Markdown (ẩn URL khi rời con trỏ, hiện `[label](url)` khi sửa trong Write)
- Tài liệu chuẩn quỹ đạo: [ESA Orbital Mechanics Guide](https://www.esa.int)
- Liên kết có định dạng lồng nhau: [**NASA** *Station Telemetry*](https://www.nasa.gov)
- Gợi ý test Smart Paste: bôi đen cụm từ `trung tâm điều khiển` rồi nhấn `Ctrl+V` với một URL `https://example.com`.
- Gợi ý test `Ctrl+K`: bôi đen một từ bất kỳ rồi nhấn `Ctrl+K`.

### 3.2 WikiLinks & Block Reference ID
- Liên kết tới chính tài liệu này: [[orbital-mission-showcase]]
- Nhảy tới tiêu đề cụ thể: [[orbital-mission-showcase#5. Bảng thông số quỹ đạo]]
- Nhảy tới khối có Block ID: [[orbital-mission-showcase#^core-telemetry]]
- Liên kết tới ghi chú chưa tồn tại (kiểm tra hiển thị broken link): [[Nhat-Ky-Chua-Ton-Tai]]

Chu kỳ lấy mẫu cảm biến lõi được khóa cố định ở mức 90 phút mỗi vòng quỹ đạo.[^delta-v] ^core-telemetry

Hệ thống tản nhiệt bức xạ hoạt động tự động khi nhiệt độ vỏ vượt ngưỡng 85°C.[^thermal]

---

## 4. Danh sách Bullet (có thụt lề), Danh sách Số, Checklist & Trích dẫn

Đoạn mở đầu trước danh sách để kiểm tra khoảng thoáng trên/dưới của khối bullet.

- Phân hệ Năng lượng Mặt trời (Cấp 1 — kiểm tra lề trái & khoảng cách sau dấu `-`)
  - Cụm Pin Cánh Trái — 42 kW (Cấp 2)
    - Bộ điều áp MPPT-A1 (Cấp 3)
    - Bộ điều áp MPPT-A2 (Cấp 3)
  - Cụm Pin Cánh Phải — 42 kW (Cấp 2)
* Phân hệ Dẫn đường Sao (dấu `*`)
+ Phân hệ Liên lạc Băng tần Ka (dấu `+`)

Đoạn văn ngắn nằm giữa hai khối danh sách để kiểm tra khoảng đệm dưới bullet.

1. Khởi động máy tính điều hướng chính
   Dòng nối tiếp mềm (test bằng `Shift+Enter` trong mục danh sách).
2. Kiểm tra con quay hồi chuyển 3 trục
3. Đồng bộ đồng hồ nguyên tử với trạm mặt đất

### Checklist kiểm tra trước khi chuyển quỹ đạo (test `Enter` nối tiếp & `Ctrl+Enter` bật/tắt)
- [x] Xác nhận áp suất khoang trung tâm ở mức 101.3 kPa
- [x] Hoàn tất sao lưu nhật ký cảm biến vòng #412
- [x] Hiệu chỉnh góc nghiêng tấm pin mặt trời +4.5°
  - [ ] Kiểm tra mô-men trục xoay trái
  - [x] Xác minh cảm biến giới hạn hành trình
- [ ] Gửi gói báo cáo tổng hợp về trạm mặt đất

### Trích dẫn (Blockquote đơn & lồng nhau)
> "Mọi thay đổi vận tốc nhỏ ở cận điểm quỹ đạo đều khuếch đại rõ rệt ở viễn điểm."
>
> > Ghi chú từ Đội Điều hành Chuyến bay Helios-7 (nhấn `Shift+Enter` trong quote để xuống dòng tiếp tục giữ `>`).

***

## 5. Bảng thông số quỹ đạo

Kiểm tra căn trái (`:---`), căn giữa (`:---:`), căn phải (`---:`), định dạng inline trong ô, inline code và dấu gạch đứng thoát (`\|`).

| Phân hệ | Trạng thái | Công suất (W) | Ghi chú kỹ thuật |
| :--- | :---: | ---: | :--- |
| **Điều hướng GNC** | `NOMINAL` | 420 | Dự phòng *kép* `A \| B` |
| **Tản nhiệt TCS** | `NOMINAL` | 685 | Vòng amoniac ổn định |
| *Liên lạc Ka-Band* | `STANDBY` | 310 | Tốc độ đỉnh `1.2 Gbps` |
| ~~Cảm biến cũ v1~~ | `OFFLINE` | 0 | Đã thay bằng cụm `v2 \| optics` |

---

## 6. Khối Mã nguồn (Code Blocks) & Copy theo Nhãn Ngôn ngữ

Nhấp vào nhãn ngôn ngữ ở góc trên bên phải mỗi khối code để copy nhanh, hoặc nhấn `Tab` / `Shift+Tab` bên trong thân code để thụt lề 2 space.

```typescript
interface OrbitSample {
  altitudeKm: number;
  velocityKmS: number;
  inclinationDeg: number;
}

export function orbitalPeriodMinutes(sample: OrbitSample): number {
  const earthRadiusKm = 6371;
  const mu = 398600.4418;
  const semiMajorAxis = earthRadiusKm + sample.altitudeKm;
  const seconds = 2 * Math.PI * Math.sqrt(Math.pow(semiMajorAxis, 3) / mu);
  return Number((seconds / 60).toFixed(2));
}
```

```rust
#[derive(Debug, Clone, Copy)]
pub struct TelemetryPacket {
    pub sequence: u64,
    pub battery_soc: f32,
    pub cabin_kpa: f32,
}

impl TelemetryPacket {
    pub fn is_healthy(&self) -> bool {
        self.battery_soc >= 25.0 && (98.0..=104.0).contains(&self.cabin_kpa)
    }
}
```

```python
def estimate_solar_output(irradiance_w_m2: float, area_m2: float, efficiency: float = 0.295) -> float:
    """Compute instantaneous electrical output in kilowatts."""
    return round((irradiance_w_m2 * area_m2 * efficiency) / 1000.0, 2)
```

```sql
SELECT subsystem,
       ROUND(AVG(power_watts), 1) AS avg_watts,
       MAX(temp_celsius) AS peak_temp
FROM helios_telemetry
WHERE orbit_cycle >= 400
GROUP BY subsystem
ORDER BY avg_watts DESC;
```

```json
{
  "station": "Helios-7",
  "orbitKm": 418.4,
  "activeCrew": 4,
  "channels": ["ka-band", "s-band", "optical-laser"]
}
```

~~~bash
# Khối code dùng fence dấu ngã (~~~)
echo "Helios-7 telemetry sync OK"
~~~

---

## 7. Biểu đồ Trực quan (Đủ 5 loại Chart của Collectives)

### 7.1 Biểu đồ Cột (`bar`) — Phân bổ Công suất theo Phân hệ (W)

```chart
type: bar
data:
  labels:
  - GNC
  - Tản nhiệt
  - Liên lạc
  - Khoa học
  - Sinh hoạt
  datasets:
  - label: Chu kỳ ngày
    data:
    - 420.0
    - 685.0
    - 310.0
    - 940.0
    - 520.0
    backgroundColor:
    - '#4f8ef7'
    - '#f59e0b'
    - '#10b981'
    - '#ec4899'
    - '#8b5cf6'
    borderColor:
    - '#4f8ef7'
    - '#f59e0b'
    - '#10b981'
    - '#ec4899'
    - '#8b5cf6'
  - label: Chu kỳ tối
    data:
    - 410.0
    - 490.0
    - 240.0
    - 610.0
    - 480.0
    backgroundColor:
    - '#4f8ef7'
    - '#f59e0b'
    - '#10b981'
    - '#ec4899'
    - '#8b5cf6'
    borderColor:
    - '#4f8ef7'
    - '#f59e0b'
    - '#10b981'
    - '#ec4899'
    - '#8b5cf6'
options:
  plugins:
    title:
      display: true
      text: Công suất tiêu thụ theo phân hệ (W)
    legend:
      display: true
collectives:
  showPercentages: true
```

### 7.2 Biểu đồ Đường (`line`) — Độ cao Quỹ đạo qua 6 Tuần (km)

```chart
type: line
options:
  plugins:
    title:
      display: true
      text: Độ cao quỹ đạo trung bình (km)
data:
  labels: [Tuần 1, Tuần 2, Tuần 3, Tuần 4, Tuần 5, Tuần 6]
  datasets:
    - label: Độ cao thực tế
      data: [416.2, 415.8, 415.1, 418.9, 418.4, 418.0]
```

### 7.3 Biểu đồ Miền (`area`) — Dung lượng Pin Lưu trữ (%)

```chart
type: line
data:
  labels:
  - 0m
  - 15m
  - 30m
  - 45m
  - 60m
  - 75m
  - 90m
  datasets:
  - label: Pin chính (%)
    data:
    - 96.0
    - 99.0
    - 98.0
    - 86.0
    - 74.0
    - 83.0
    - 95.0
    borderColor: '#4f8ef7'
    backgroundColor: '#4f8ef7'
    fill: true
options:
  plugins:
    title:
      display: true
      text: Mức pin lưu trữ theo vòng quỹ đạo (%)
    legend:
      display: true
collectives:
  showPercentages: true
```

### 7.4 Biểu đồ Tròn (`pie`) — Tỷ trọng Băng thông Truyền dữ liệu

```chart
type: pie
data:
  labels:
  - Ảnh quang học
  - Dữ liệu cảm biến
  - Video HD
  - Nhật ký hệ thống
  datasets:
  - label: Băng thông
    data:
    - 42.0
    - 28.0
    - 20.0
    - 10.0
    backgroundColor:
    - '#4f8ef7'
    - '#f59e0b'
    - '#10b981'
    - '#ec4899'
options:
  plugins:
    title:
      display: true
      text: Tỷ trọng băng thông dữ liệu (%)
    legend:
      display: true
collectives:
  showPercentages: true
```

### 7.5 Biểu đồ Vành khuyên (`doughnut`) — Phân bổ Thời gian Thí nghiệm

```chart
type: doughnut
data:
  labels:
  - Vật liệu vi trọng lực
  - Sinh học thực vật
  - Quan sát Trái đất
  - Bảo trì
  datasets:
  - label: Giờ mỗi tuần
    data:
    - 18.0
    - 12.0
    - 14.0
    - 8.0
    backgroundColor:
    - '#4f8ef7'
    - '#f59e0b'
    - '#10b981'
    - '#ec4899'
options:
  plugins:
    title:
      display: true
      text: Phân bổ thời gian thí nghiệm (giờ/tuần)
    legend:
      display: true
collectives:
  showPercentages: true
```

---

## 8. Kiểm tra HTML thô trong Markdown (KHÔNG được render)

Theo thiết kế của Collectives, HTML viết bên trong file `.md` phải hiển thị **nguyên văn dạng chữ thô**, không biến thành phần tử DOM. Để kiểm tra render HTML, hãy mở file riêng `orbital-mission-dashboard.html` cùng thư mục.

<div class="markdown-raw-html-check">
  <strong>Thẻ HTML này phải hiển thị nguyên văn trong file .md</strong>
</div>

<details>
  <summary>Thẻ details trong Markdown cũng giữ nguyên dạng source</summary>
  <p>Phím tắt ví dụ: <kbd>Ctrl+Enter</kbd></p>
</details>

---

## 9. Chú thích cuối trang (Footnotes)

Di chuột lên các chỉ số `[^delta-v]` và `[^thermal]` ở mục 3.2 để xem tooltip chú thích.

[^delta-v]: Delta-v (Δv) là tổng biến thiên vận tốc cần thiết để thực hiện thao tác nâng hoặc điều chỉnh quỹ đạo.
[^thermal]: Hệ thống kiểm soát nhiệt chủ động sử dụng hai vòng dẫn amoniac độc lập kết nối tới các cánh tản nhiệt ngoài vỏ trạm.
