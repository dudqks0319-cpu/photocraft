# PhotoCraft Studio 한국어 사진 작업실 · 0.24.6-ko.5

이 포크의 소스에서 직접 빌드한 앱에 적용됩니다. 원본 프로젝트에서 받은 설치 프로그램에는 이 변경이 들어 있지 않습니다. Mac용 한국어 빌드는 craft-i18n.rev에 지정된 storytold/craft-i18n 자료 전체를 사용합니다. 일부 전문 도구는 영문으로 표시됩니다.

## Mac에서 인물 자동으로 따기

1. **사진 열기**로 인물 사진을 열고 인물이 있는 사진 레이어를 고릅니다.
2. **부분 따기 → 인물 자동으로 따기**를 누릅니다. 현재 레이어 전체를 Mac에서 처리하며 원본은 그대로 둡니다. 선택선 대신 보관함에 투명한 조각과 미리보기가 생깁니다.
3. **사진 열기**로 배경을 열고 **사진 합치기 → 조각 1 → 배경 크기에 맞춰 붙이기**를 선택합니다. 큰 조각만 비율을 유지해 줄입니다. 원래 해상도가 필요하면 **그대로 붙이기**를 선택하세요.
4. **위치 이동**과 **크기·각도 조절**로 배치합니다. **그림자 설정**에서 농도를 정하고 **그림자 적용**을 누릅니다. 기본 농도는 28입니다. 아래쪽의 가까운 사진 레이어에서 밝은 쪽을 추정해 반대편에 그림자를 만듭니다. 밝기 차이가 작으면 120°를 사용합니다. 하늘이나 밝은 물건 때문에 방향이 어긋나면 자동 추정을 끄고 각도를 직접 지정하세요.
5. **작업 저장**으로 편집용 .pcraft 또는 PSD를 남기고 **완성본 내보내기**로 공유용 PNG를 저장합니다.

### 단체 사진에서 한 사람 고르기

**부분 따기 → 네모로 선택**으로 원하는 사람의 얼굴이나 몸통 안쪽을 작게 표시하고 **선택한 한 명 따기**를 누르세요. 표시한 네모는 누구를 선택할지 알려 주는 단서입니다. 인물을 구분하면 네모 바깥의 몸도 함께 담깁니다. 두 사람이 겹쳐 있으면 네모를 줄여 다시 시도하세요. 여러 사람을 함께 담을 때는 **인물 자동으로 따기**를 사용합니다.

### 누끼 가장자리 확인과 복원

1. **조각 → 크게 미리보기**에서 배경을 어둡게, 밝게 또는 초록색으로 바꿔 경계에 남은 색을 확인하세요.
2. 원본 사진을 열어 둔 상태에서 **조각 → 누끼 수정 사본 → 원본 배경을 포함해 열기**를 누릅니다. 자동으로 딴 인물이나 직접 선택한 부분을 별도 탭의 마스크로 옮깁니다. 원본 레이어를 바꾸거나 닫았다면 다시 따세요.
3. **부분 따기**에서 손으로 그리거나 네모로 표시한 뒤 **선택한 곳 복원** 또는 **선택한 곳 숨기기**를 누릅니다. **경계 자동 보정**은 선택선과 관계없이 마스크 전체에 적용됩니다. 실행 취소와 다시 실행으로 비교하세요. 머리카락 주변만 고치려면 **경계 직접 다듬기 → 가장자리 다듬기 브러시 도구**로 경계를 칠하세요. 고급 창의 별도 머리카락 자동 감지 기능은 지원되지 않습니다. 원래 사진에 보이는 부분만 복원할 수 있습니다.
4. **수정본 담기**로 마스크를 적용한 레이어 전체를 새 조각에 담아 합성합니다. 수정 사본과 수정본 담기는 1,600만 화소까지 지원합니다.

**공유 전 확인**  수정 사본을 PSD나 .pcraft로 저장하면 가렸던 원본 배경도 함께 저장됩니다. 배경을 공개하지 않으려면 **완성본 내보내기**로 PNG를 저장하고 결과를 확인하세요.

### 얼굴색 맞추기

얼굴을 찾은 조각은 **얼굴만 자동 보정해 붙이기**도 지원합니다. 붙이기 전에 배경에서 원하는 피부색을 작게 선택하세요. 가장 큰 얼굴의 양 볼을 표본으로 삼고 얼굴 안쪽의 가까운 색만 보정합니다. 첫 강도는 40입니다. 얼굴 전체를 정밀하게 분류하지 않으므로 옆얼굴이나 가려진 얼굴은 수동 보정을 권합니다.

macOS 14 이상에서 동봉된 PortraitMask가 필요합니다. 1,600만 화소까지 지원합니다. 인물 자동으로 따기는 머리카락처럼 경계가 복잡한 곳에서 원본의 밝기 차이를 참고합니다. 한 명만 고르는 경우에는 손에 든 물건이 제외될 수 있습니다. 머리카락이 빠지거나 불필요한 부분이 남으면 아래 수동 선택을 이용하세요.

## 다른 사진에 인물 넣기 · 수동 선택

1. 사진 열기로 원본을 엽니다. 부분 따기에서 사물 선택으로 인물을 둘러싸거나 손으로 따기로 직접 그립니다.
2. 가장자리 다듬기로 머리카락 등 경계를 보정합니다. 올바른 사진 레이어가 선택됐는지 확인합니다.
3. 선택 부분 담기를 누릅니다. 별도 파일이 필요하면 선택 부분을 새 레이어로 만든 다음 현재 레이어 PNG 저장을 사용합니다. 기존 배경 레이어에서 저장하면 전체 사진이 저장됩니다.
4. 사진 열기로 배경 파일을 엽니다. 사진 합치기에서 조각 메뉴를 열고 그대로 붙이기를 선택합니다. 위치 이동과 크기·각도 조절로 배치합니다.
5. 완성본 내보내기로 결과물을 저장합니다. 편집 가능한 작업은 별도 파일로 저장하세요.

## 색감 맞추기

- 피부색은 먼저 전체 인물을 보관함에 담고, 원본 볼의 작은 영역만 다시 선택해 선택한 피부색 기억을 누릅니다. 배경에서 원하는 피부색 영역을 선택하고 조각 메뉴의 기억한 피부색만 맞춰 붙이기를 누릅니다. 첫 시도는 강도 30~50을 권장합니다.
- 주변색은 배경에서 참고할 영역을 선택한 후 조각 메뉴의 선택한 주변색에 맞춰 붙이기를 누릅니다. 배경과 조각의 평균 RGB 차이를 반영합니다.
- 두 방법 모두 붙이기 전에 강도를 지정합니다. 결과가 과하면 실행 취소 후 강도를 낮춥니다. 피부색과 비슷한 옷이나 배경도 바뀔 수 있습니다. 의상 색을 유지하려면 자동으로 딴 조각의 얼굴 전용 보정을 선택하세요.
- 담기와 색 표본 추출은 선택한 사진 레이어를 직접 읽습니다. 별도의 선택 복사 버튼은 설정에 따라 시스템 클립보드를 바꿀 수 있습니다. 임시 보관함은 8비트 RGBA, 최대 8개, 전체 128 MB, 조각당 1600만 화소입니다. 종료 전에 필요한 자료를 파일로 저장하세요.

## 윤곽선과 보정

선 그리기에서 빈 레이어를 추가한 다음 연필 또는 질감 브러시를 고릅니다. 원본에 직접 그리지 않아야 윤곽선을 따로 저장할 수 있습니다. 세부 설정과 레이어 관리는 전문가 모드에서 가능합니다. 기존 도구의 대화상자는 기존 언어 설정을 따릅니다.

## 개발 및 검증

원본 README의 Rust 및 운영체제별 빌드 요구 사항을 준비한 뒤 저장소 루트에서 실행합니다. Mac용은 아래 빌드 후 packaging/macos/studio-local.sh에 바이너리 디렉터리와 비어 있는 출력 디렉터리를 전달합니다. 개발용 도우미도 앱 실행 파일과 같은 폴더에 있어야 합니다.

    git clone https://github.com/storytold/craft-i18n.git craft-i18n
    git -C craft-i18n checkout --detach "$(cat craft-i18n.rev)"
    export CRAFT_I18N_DIR="$PWD/craft-i18n" CRAFT_I18N_REQUIRED=1
    cargo test --locked -p photocraft-ui-egui --lib easy_ko
    cargo build --locked --release -p photocraft -p photocraft-cli --features heif
    bash packaging/macos/studio-local.sh target/release target/studio
    cargo test --locked --workspace

생성되는 `target/studio/PhotoCraft Studio.app`은 이 Mac에서 직접 사용하기 위한 로컬 서명본입니다. 설정은 사용자 라이브러리의 Application Support/PhotoCraft Studio에 저장됩니다. 배포용 공증이나 설치를 자동 실행하지 않습니다.

### 공개 표본으로 검사하기

[scikit-image 예제](https://scikit-image.org/docs/stable/api/skimage.data)의 astronaut.png와 rocket.jpg를 빈 전용 폴더 `target/studio/fixtures`에 넣습니다. 단체 사진 검사는 [NASA 아폴로 11호 승무원 사진](https://commons.wikimedia.org/wiki/File:Photograph_of_the_Apollo_11_Crew_-_NARA_-_4957611.jpg) 원본 2800×2149를 group.jpg로 추가합니다. 원본 사진은 저장소에 포함하지 않습니다.

    export PHOTOCRAFT_KO_FIXTURES="$PWD/target/studio/fixtures"
    export PHOTOCRAFT_PORTRAIT_FIXTURES="$PHOTOCRAFT_KO_FIXTURES"
    cp "target/studio/PhotoCraft Studio.app/Contents/MacOS/PortraitMask" target/studio/PortraitMask
    cargo test --locked -p photocraft-ui-egui --lib -- easy_ko app::shelf::portrait_tests:: --nocapture --test-threads=1
    python3 easy-studio/check_photos.py target/release/photocraft-cli "$PHOTOCRAFT_KO_FIXTURES/astronaut.png"

마지막 명령은 Pillow가 필요합니다. 인물 시험은 portrait.png, portrait.psd, portrait.pcraft 및 단체 사진이 있으면 individual.png를 씁니다. [아이폰 HEIC 표본](https://managingwp.github.io/heic-ios18-fix/samples/)의 세로 방향을 확인할 때는 3024×4032로 열리는지 검사하세요.

PHOTOCRAFT_KO_FIXTURES를 astronaut.png와 rocket.jpg가 있는 전용 시험 폴더로 지정하면 그 안에 result.psd, result.png, result.pcraft를 기록합니다. 기존 결과 파일이 없는 폴더를 사용하세요. 네이티브 테스트는 모드 전환 후 문서 유지, 조각을 새 레이어로 붙이기, 유사색 보정과 투명도 보존을 검사합니다. 실제 앱에서는 작은 창과 전체 화면, 한글 표시, PSD 재열기, 레이어·마스크 보존, 실행 취소와 재실행, 큰 사진에서의 응답성을 별도 확인하세요.

## 브라우저용 간편 편집기

easy-studio/studio.html을 내려받아 데스크톱 브라우저에서 엽니다. 간편판은 별도로 동작하며 네이티브 문서와 실시간 동기화하지 않습니다. PNG로 교환하세요. 인물 자동 분리는 Mac 앱에서 사용하세요. 웹판은 합치기에서 그림자 농도와 빛 방향, 배경 크기에 맞추기를 지원합니다. 한 번에 한 조각을 올리며 합성 확정 시 배경과 합쳐집니다. 창을 닫으면 조각이 사라집니다.

    cd easy-studio
    npm install --no-save --no-package-lock @napi-rs/canvas
    node pixels.cjs
    python3 -m pip install playwright Pillow
    python3 -m playwright install chromium
    python3 test_studio.py

픽셀 테스트는 생성한 단색 테스트 이미지를 사용합니다. 브라우저 조작 테스트와 네이티브 앱 테스트는 따로 실행해야 합니다.
