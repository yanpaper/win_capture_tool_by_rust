# Win Scroll Capture (Rust)

Windows에서 어떤 창이든 원하는 가로·세로 영역을 지정해 스크롤 캡처하고, `ESC` 키로 즉시 종료한 뒤 크롭할 수 있는 데스크톱 유틸리티입니다.

## 주요 기능

1. **어떤 창에서든 스크롤 캡처**: Win32 GDI(`BitBlt`)와 `SendInput(MOUSEEVENTF_WHEEL)`을 사용해 브라우저, Electron 앱, PDF 뷰어, 탐색기 등 모든 창에서 동작합니다.
2. **ESC로 즉시 스크롤 종료**: `GetAsyncKeyState(VK_ESCAPE)` 폴링으로 대상 창이 포커스된 상태에서도 `ESC`를 누르면 즉시 캡처를 멈추고 편집 화면으로 이동합니다.
3. **캡처 범위(가로·세로) 지정**: 전체 화면 오버레이에서 마우스 드래그로 가로·세로 영역을 지정하거나, 메인 화면에서 좌표/가로/세로 값을 직접 수정해 재캡처할 수 있습니다.
4. **캡처 완료 후 크롭·모자이크 편집기**: 8방향 핸들 드래그 및 수치 입력으로 원하는 부분만 크롭하고, **모자이크 모드**로 가릴 영역을 드래그할 수 있습니다(`Ctrl+Z` 실행 취소 지원). 클립보드 복사 또는 PNG/JPEG로 저장합니다. (긴 이미지는 세로 타일 분할 렌더링으로 GPU 텍스처 제한 없이 표시됩니다.)

## 빌드 및 실행

```powershell
cargo test
cargo build --release
```

빌드된 실행 파일: `target\release\win-scroll-capture.exe`
